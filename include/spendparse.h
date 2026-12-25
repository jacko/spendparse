/* spendparse C API (build with --features c-api). Strings are UTF-8; results are JSON:
 * {"text": ..., "items": [{"amount", "currency", "date", "desc", "category", "named", "spoken", "confidence", "top3",
 *                          "needs_review"}]}
 * "spoken": the words that named the category, in the nominative, when there is no "desc".
 */
#ifndef SPENDPARSE_H
#define SPENDPARSE_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Several threads may call spendparse_parse on one object at once; no other call may run beside it. */
typedef struct SpendParse SpendParse;

/* Bytes of models/ru.model, and of models/ru.index or NULL. NULL on error. The bytes may be freed after the call. */
SpendParse *spendparse_new(const uint8_t *model, size_t model_len, const uint8_t *index, size_t index_len);

/* The version of the loaded model, like "ru-1". Free it with spendparse_string_free. */
char *spendparse_version(const SpendParse *p);

/* The format of the model files this library reads. Compare it with "format" in models/models.json before a download. */
uint32_t spendparse_format(void);

/* One phrase; today is "YYYY-MM-DD". Free the result with spendparse_string_free. NULL on bad input. */
char *spendparse_parse(const SpendParse *p, const char *phrase, const char *today);

/* Adds a labelled example (a confirmed expense, or an example of a new category). The same description gets this label
 * from then on; similar ones lean to it. 1 if added. */
int32_t spendparse_add_example(SpendParse *p, const char *phrase, const char *label);

/* 1 if two names are the same words in any form («работа», «работы»), else 0. */
int32_t spendparse_same_words(const char *a, const char *b);

void spendparse_string_free(char *s);
void spendparse_free(SpendParse *p);

#ifdef __cplusplus
}
#endif

#endif
