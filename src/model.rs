//! The encoder: forward pass only.
//!
//! The model file, little endian:
//!     "ENLU" u32 version | u32 n_config, u32 config[n] | u32 n_tensors, then per tensor:
//!     u16 name_len, name | u8 dtype (0 f32, 1 int8 rows) | u8 ndim, u32 dims[ndim] |
//!     f32: data[prod(dims)]  /  int8: f32 scale[dims[0]], i8 data[prod(dims)]  (row r = q[r] * scale[r])
//!     | "WORD" section: the word lists of the rules (words.rs) | "EXMP" section: the examples (examples.rs)

use alloc::string::String;
use alloc::vec::Vec;

use crate::Error;
use crate::features::{Features, N_FLAGS};
use crate::math::{exp, gelu, sqrt};
use crate::words::Words;

/// The format of the model file. 3: the examples are inside, before they were a file of their own.
pub const FORMAT: u32 = 3;
const LN_EPS: f64 = 1e-5;

/// Model sizes, in the order of the file.
#[derive(Clone, Copy, Debug)]
pub struct Config {
    pub n_buckets: usize,
    pub max_tokens: usize,
    pub max_tri: usize,
    pub n_flags: usize,
    pub emb: usize,
    pub d: usize,
    pub layers: usize,
    pub heads: usize,
    pub ffn: usize,
    pub vec: usize,
    pub n_tags: usize,
}

pub(crate) struct Reader<'a> {
    pub b: &'a [u8],
    pub p: usize,
}

impl<'a> Reader<'a> {
    pub fn take(&mut self, n: usize) -> Result<&'a [u8], Error> {
        let end = self.p.checked_add(n).filter(|&e| e <= self.b.len()).ok_or(Error::Format("truncated file"))?;
        let s = &self.b[self.p..end];
        self.p = end;
        Ok(s)
    }
    /// Room for n things read from here on: a broken count must end in an error, not in a huge allocation.
    pub fn room<T>(&self, n: usize) -> Vec<T> {
        Vec::with_capacity(n.min(self.b.len() - self.p))
    }
    pub fn u8(&mut self) -> Result<u8, Error> {
        Ok(self.take(1)?[0])
    }
    pub fn u16(&mut self) -> Result<u16, Error> {
        let s = self.take(2)?;
        Ok(u16::from_le_bytes([s[0], s[1]]))
    }
    pub fn u32(&mut self) -> Result<u32, Error> {
        let s = self.take(4)?;
        Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }
    pub fn f32s(&mut self, n: usize) -> Result<Vec<f32>, Error> {
        let s = self.take(n.checked_mul(4).ok_or(Error::Format("bad size"))?)?;
        Ok(s.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect())
    }
    pub fn str(&mut self, n: usize) -> Result<String, Error> {
        core::str::from_utf8(self.take(n)?).map(String::from).map_err(|_| Error::Format("bad utf-8"))
    }
}

enum Data {
    F32(Vec<f32>),
    I8 { scale: Vec<f32>, q: Vec<i8> },
}

struct Tensor {
    name: String,
    dims: Vec<usize>,
    data: Data,
}

impl Tensor {
    /// Values as f32 (int8 rows dequantized: q * scale).
    fn f32(self) -> Vec<f32> {
        match self.data {
            Data::F32(v) => v,
            Data::I8 { scale, q } => {
                let cols = if self.dims.is_empty() { 0 } else { q.len() / self.dims[0].max(1) };
                q.iter().enumerate().map(|(i, &x)| x as f32 * scale[i / cols.max(1)]).collect()
            }
        }
    }
}

/// Embedding table kept as int8 rows; a row is dequantized when looked up.
struct Table {
    rows: usize,
    dim: usize,
    scale: Vec<f32>,
    q: Vec<i8>,
}

impl Table {
    fn add_row(&self, id: u32, out: &mut [f32]) {
        let r = id as usize % self.rows;
        let s = self.scale[r];
        for (o, &x) in out.iter_mut().zip(&self.q[r * self.dim..(r + 1) * self.dim]) {
            *o += x as f32 * s;
        }
    }
}

struct Linear {
    n_out: usize,
    w: Vec<f32>, // [n_in, n_out]: one column of the matrix after another
    b: Vec<f32>,
}

impl Linear {
    /// [n_out, n_in] as in the file -> columns.
    fn new(rows: Vec<f32>, b: Vec<f32>, n_in: usize, n_out: usize) -> Linear {
        let mut w = vec![0.0f32; rows.len()];
        for o in 0..n_out {
            for i in 0..n_in {
                w[i * n_out + o] = rows[o * n_in + i];
            }
        }
        Linear { n_out, w, b }
    }

    /// Every output is the sum over the inputs in their order, then the bias: the same additions in the same order
    /// as a row at a time, but the loop over the outputs has no chain, so it runs in SIMD.
    fn apply(&self, x: &[f32], y: &mut [f32]) {
        let n = self.n_out;
        let y = &mut y[..n];
        y.fill(0.0);
        let mut cols = self.w.chunks_exact(4 * n);
        let mut xs = x.chunks_exact(4);
        for (c, x) in (&mut cols).zip(&mut xs) {
            let (c0, c1, c2, c3) = (&c[..n], &c[n..2 * n], &c[2 * n..3 * n], &c[3 * n..4 * n]);
            for o in 0..n {
                let mut s = y[o];
                s += c0[o] * x[0];
                s += c1[o] * x[1];
                s += c2[o] * x[2];
                s += c3[o] * x[3];
                y[o] = s;
            }
        }
        for (c, &x) in cols.remainder().chunks_exact(n).zip(xs.remainder()) {
            for o in 0..n {
                y[o] += c[o] * x;
            }
        }
        for o in 0..n {
            y[o] += self.b[o];
        }
    }
}

struct Norm {
    w: Vec<f32>,
    b: Vec<f32>,
}

impl Norm {
    fn apply(&self, x: &[f32], y: &mut [f32]) {
        let n = x.len() as f64;
        let mean = x.iter().map(|&v| v as f64).sum::<f64>() / n;
        let var = x.iter().map(|&v| (v as f64 - mean) * (v as f64 - mean)).sum::<f64>() / n;
        let inv = 1.0 / sqrt(var + LN_EPS);
        for i in 0..x.len() {
            y[i] = (((x[i] as f64 - mean) * inv) as f32) * self.w[i] + self.b[i];
        }
    }
}

struct Block {
    ln1: Norm,
    qkv: Linear,
    out: Linear,
    ln2: Norm,
    ff1: Linear,
    ff2: Linear,
}

pub struct Model {
    pub config: Config,
    /// Every word the rules know: the language of this model.
    pub words: Words,
    word: Table,
    tri: Table,
    inp: Linear,
    pos: Vec<f32>, // [max_tokens, d]
    blocks: Vec<Block>,
    ln: Norm,
    tags: Linear,
    vec: Linear,
}

fn read_file(r: &mut Reader) -> Result<(Vec<u32>, Vec<Tensor>, Words), Error> {
    if r.take(4)? != b"ENLU" {
        return Err(Error::Format("not a spendparse model file"));
    }
    if r.u32()? != FORMAT {
        return Err(Error::Format("unsupported model file version"));
    }
    let nc = r.u32()? as usize;
    let mut cfg = r.room(nc);
    for _ in 0..nc {
        cfg.push(r.u32()?);
    }
    let nt = r.u32()? as usize;
    let mut ts = Vec::new();
    for _ in 0..nt {
        let nl = r.u16()? as usize;
        let name = r.str(nl)?;
        let dtype = r.u8()?;
        let ndim = r.u8()? as usize;
        let mut dims = Vec::with_capacity(ndim);
        for _ in 0..ndim {
            dims.push(r.u32()? as usize);
        }
        let n = dims.iter().try_fold(1usize, |n, &d| n.checked_mul(d)).ok_or(Error::Format("bad size"))?;
        let data = match dtype {
            0 => Data::F32(r.f32s(n)?),
            1 => {
                let scale = r.f32s(*dims.first().ok_or(Error::Format("int8 tensor without rows"))?)?;
                let q = r.take(n)?.iter().map(|&b| b as i8).collect();
                Data::I8 { scale, q }
            }
            _ => return Err(Error::Format("unknown tensor dtype")),
        };
        ts.push(Tensor { name, dims, data });
    }
    let words = Words::read(r)?;
    Ok((cfg, ts, words))
}

struct Tensors(Vec<Option<Tensor>>);

impl Tensors {
    fn take(&mut self, name: &str, dims: &[usize]) -> Result<Tensor, Error> {
        let t = self
            .0
            .iter_mut()
            .find(|t| t.as_ref().is_some_and(|t| t.name == name))
            .and_then(Option::take)
            .ok_or(Error::Missing(String::from(name)))?;
        if t.dims != dims {
            return Err(Error::Shape(String::from(name)));
        }
        Ok(t)
    }
    fn f32(&mut self, name: &str, dims: &[usize]) -> Result<Vec<f32>, Error> {
        Ok(self.take(name, dims)?.f32())
    }
    fn linear(&mut self, name: &str, n_in: usize, n_out: usize) -> Result<Linear, Error> {
        Ok(Linear::new(
            self.f32(&alloc::format!("{name}.weight"), &[n_out, n_in])?,
            self.f32(&alloc::format!("{name}.bias"), &[n_out])?,
            n_in,
            n_out,
        ))
    }
    fn norm(&mut self, name: &str, d: usize) -> Result<Norm, Error> {
        Ok(Norm {
            w: self.f32(&alloc::format!("{name}.weight"), &[d])?,
            b: self.f32(&alloc::format!("{name}.bias"), &[d])?,
        })
    }
    fn table(&mut self, name: &str, rows: usize, dim: usize) -> Result<Table, Error> {
        let t = self.take(name, &[rows, dim])?;
        match t.data {
            Data::I8 { scale, q } => Ok(Table { rows, dim, scale, q }),
            Data::F32(_) => Err(Error::Format("embedding tables must be int8")),
        }
    }
}

impl Model {
    /// Everything but the examples.
    pub(crate) fn read(r: &mut Reader) -> Result<Model, Error> {
        let (cfg, ts, words) = read_file(r)?;
        if cfg.len() < 11 {
            return Err(Error::Format("short config"));
        }
        let c = Config {
            n_buckets: cfg[0] as usize,
            max_tokens: cfg[1] as usize,
            max_tri: cfg[2] as usize,
            n_flags: cfg[3] as usize,
            emb: cfg[4] as usize,
            d: cfg[5] as usize,
            layers: cfg[6] as usize,
            heads: cfg[7] as usize,
            ffn: cfg[8] as usize,
            vec: cfg[9] as usize,
            n_tags: cfg[10] as usize,
        };
        if cfg[..11].contains(&0) {
            return Err(Error::Format("a zero in the config"));
        }
        if c.n_flags != N_FLAGS || c.n_tags != words.tags.len() || c.heads == 0 || !c.d.is_multiple_of(c.heads) {
            return Err(Error::Format("model does not match this runtime (flags, tags or heads)"));
        }
        let mut t = Tensors(ts.into_iter().map(Some).collect());
        let mut blocks = Vec::new();
        for i in 0..c.layers {
            let p = alloc::format!("blocks.{i}");
            blocks.push(Block {
                ln1: t.norm(&alloc::format!("{p}.ln1"), c.d)?,
                qkv: t.linear(&alloc::format!("{p}.qkv"), c.d, 3 * c.d)?,
                out: t.linear(&alloc::format!("{p}.out"), c.d, c.d)?,
                ln2: t.norm(&alloc::format!("{p}.ln2"), c.d)?,
                ff1: t.linear(&alloc::format!("{p}.ff1"), c.d, c.ffn)?,
                ff2: t.linear(&alloc::format!("{p}.ff2"), c.ffn, c.d)?,
            });
        }
        Ok(Model {
            word: t.table("word.weight", c.n_buckets, c.emb)?,
            tri: t.table("tri.weight", c.n_buckets, c.emb)?,
            inp: t.linear("inp", 2 * c.emb + c.n_flags, c.d)?,
            pos: t.f32("pos.weight", &[c.max_tokens, c.d])?,
            blocks,
            ln: t.norm("ln", c.d)?,
            tags: t.linear("tags", c.d, c.n_tags)?,
            vec: t.linear("vec", c.d, c.vec)?,
            config: c,
            words,
        })
    }

    /// Hidden states h [T, d] of a featurized phrase.
    pub fn encode(&self, f: &Features) -> Vec<f32> {
        let c = &self.config;
        let (t_len, d) = (f.word.len(), c.d);
        let mut h = vec![0.0f32; t_len * d];
        let mut x = vec![0.0f32; 2 * c.emb + c.n_flags];
        for t in 0..t_len {
            x.iter_mut().for_each(|v| *v = 0.0);
            self.word.add_row(f.word[t], &mut x[..c.emb]);
            let tri = &f.tri[t];
            let te = &mut x[c.emb..2 * c.emb];
            for &id in tri {
                self.tri.add_row(id, te);
            }
            let n = tri.len().max(1) as f32;
            te.iter_mut().for_each(|v| *v /= n);
            for (k, &fl) in f.flags[t].iter().enumerate() {
                x[2 * c.emb + k] = fl as f32;
            }
            let row = &mut h[t * d..(t + 1) * d];
            self.inp.apply(&x, row);
            for (v, p) in row.iter_mut().zip(&self.pos[t * d..(t + 1) * d]) {
                *v += p;
            }
        }
        for blk in &self.blocks {
            self.block(blk, &mut h, t_len);
        }
        let mut out = vec![0.0f32; t_len * d];
        for t in 0..t_len {
            self.ln.apply(&h[t * d..(t + 1) * d], &mut out[t * d..(t + 1) * d]);
        }
        out
    }

    fn block(&self, b: &Block, h: &mut [f32], t_len: usize) {
        let c = &self.config;
        let d = c.d;
        let hd = d / c.heads;
        let scale = (1.0 / sqrt(hd as f64)) as f32;
        let mut a = vec![0.0f32; d];
        let mut qkv = vec![0.0f32; t_len * 3 * d];
        for t in 0..t_len {
            b.ln1.apply(&h[t * d..(t + 1) * d], &mut a);
            b.qkv.apply(&a, &mut qkv[t * 3 * d..(t + 1) * 3 * d]);
        }
        let mut y = vec![0.0f32; t_len * d];
        let mut att = vec![0.0f32; t_len];
        for head in 0..c.heads {
            let o = head * hd;
            for t in 0..t_len {
                let q = &qkv[t * 3 * d + o..t * 3 * d + o + hd];
                let mut mx = f32::NEG_INFINITY;
                for s in 0..t_len {
                    let k = &qkv[s * 3 * d + d + o..s * 3 * d + d + o + hd];
                    let mut dot = 0.0f32;
                    for j in 0..hd {
                        dot += q[j] * k[j];
                    }
                    att[s] = dot * scale;
                    if att[s] > mx {
                        mx = att[s];
                    }
                }
                let mut sum = 0.0f64;
                for s in 0..t_len {
                    let e = exp((att[s] - mx) as f64);
                    att[s] = e as f32;
                    sum += e;
                }
                let yt = &mut y[t * d + o..t * d + o + hd];
                for s in 0..t_len {
                    let w = (att[s] as f64 / sum) as f32;
                    let v = &qkv[s * 3 * d + 2 * d + o..s * 3 * d + 2 * d + o + hd];
                    for j in 0..hd {
                        yt[j] += w * v[j];
                    }
                }
            }
        }
        let mut z = vec![0.0f32; d];
        let mut f1 = vec![0.0f32; c.ffn];
        for t in 0..t_len {
            let ht = &mut h[t * d..(t + 1) * d];
            b.out.apply(&y[t * d..(t + 1) * d], &mut z);
            ht.iter_mut().zip(&z).for_each(|(v, u)| *v += u);
            b.ln2.apply(ht, &mut a);
            b.ff1.apply(&a, &mut f1);
            f1.iter_mut().for_each(|v| *v = gelu(*v));
            b.ff2.apply(&f1, &mut z);
            ht.iter_mut().zip(&z).for_each(|(v, u)| *v += u);
        }
    }

    /// Tag logits [T, n_tags].
    pub fn tag_logits(&self, h: &[f32]) -> Vec<f32> {
        let (d, nt) = (self.config.d, self.config.n_tags);
        let t_len = h.len() / d;
        let mut out = vec![0.0f32; t_len * nt];
        for t in 0..t_len {
            self.tags.apply(&h[t * d..(t + 1) * d], &mut out[t * nt..(t + 1) * nt]);
        }
        out
    }

    /// L2-normalised description vector: mean of h over the tokens idx, projected.
    pub fn desc_vector(&self, h: &[f32], idx: &[usize]) -> Option<Vec<f32>> {
        if idx.is_empty() {
            return None;
        }
        let d = self.config.d;
        let mut pooled = vec![0.0f32; d];
        for &i in idx {
            pooled.iter_mut().zip(&h[i * d..(i + 1) * d]).for_each(|(p, v)| *p += v);
        }
        let n = idx.len() as f32;
        pooled.iter_mut().for_each(|p| *p /= n);
        let mut v = vec![0.0f32; self.config.vec];
        self.vec.apply(&pooled, &mut v);
        normalize(&mut v);
        Some(v)
    }
}

pub(crate) fn normalize(v: &mut [f32]) {
    let n = sqrt(v.iter().map(|&x| x as f64 * x as f64).sum::<f64>()).max(1e-12) as f32;
    v.iter_mut().for_each(|x| *x /= n);
}
