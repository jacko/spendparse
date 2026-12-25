//! models.json tells the apps about new models, so it must match the files next to it.

use spendparse::{FORMAT, Parser};

fn read(file: &str) -> Vec<u8> {
    std::fs::read(format!("{}/models/{file}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn sha256(data: &[u8]) -> String {
    // The constants are the fractions of the square and cube roots of the first primes.
    let primes: Vec<u64> = (2..312).filter(|n| (2..*n).all(|d| n % d != 0)).collect();
    let root = |n: u64, power: u32| {
        let (mut low, mut high) = (0u128, 1u128 << 40);
        while high - low > 1 {
            let mid = (low + high) / 2;
            if mid.pow(power) <= (n as u128) << (32 * power) { low = mid } else { high = mid }
        }
        low as u32
    };
    let k: Vec<u32> = primes.iter().map(|&p| root(p, 3)).collect();
    let mut h: Vec<u32> = primes[..8].iter().map(|&p| root(p, 2)).collect();

    let mut bytes = data.to_vec();
    bytes.push(0x80);
    while bytes.len() % 64 != 56 {
        bytes.push(0);
    }
    bytes.extend((data.len() as u64 * 8).to_be_bytes());
    for block in bytes.chunks(64) {
        let mut w: Vec<u32> = block.chunks(4).map(|b| u32::from_be_bytes(b.try_into().unwrap())).collect();
        for i in 16..64 {
            let (a, b) = (w[i - 15], w[i - 2]);
            let s0 = a.rotate_right(7) ^ a.rotate_right(18) ^ (a >> 3);
            let s1 = b.rotate_right(17) ^ b.rotate_right(19) ^ (b >> 10);
            w.push(w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1));
        }
        let mut v = h.clone();
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let choice = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7].wrapping_add(s1).wrapping_add(choice).wrapping_add(k[i]).wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let majority = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            v.rotate_right(1);
            v[4] = v[4].wrapping_add(t1);
            v[0] = t1.wrapping_add(s0).wrapping_add(majority);
        }
        h.iter_mut().zip(v).for_each(|(h, v)| *h = h.wrapping_add(v));
    }
    h.iter().map(|x| format!("{x:08x}")).collect()
}

#[test]
fn models_json_matches_the_files() {
    let json = String::from_utf8(read("models.json")).unwrap();
    let (model, index) = (read("ru.model"), read("ru.index"));
    let version = Parser::load(&model, Some(&index)).unwrap().version().to_string();
    assert!(version.starts_with("ru-"), "{version}");
    let mut want = vec![format!("\"version\": \"{version}\""), format!("\"format\": {FORMAT},")];
    for (file, data) in [("ru.model", &model), ("ru.index", &index)] {
        want.push(format!("releases/download/{version}/{file}\""));
        want.push(format!("\"size\": {},", data.len()));
        want.push(format!("\"sha256\": \"{}\"", sha256(data)));
    }
    for w in want {
        assert!(json.contains(&w), "models.json has no {w}");
    }
}

#[test]
fn index_of_another_model_is_refused() {
    let mut index = read("ru.index");
    index.pop();
    index.push(b'0');
    assert!(Parser::load(&read("ru.model"), Some(&index)).is_err());
}
