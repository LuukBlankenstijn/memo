#ifndef MEMO_H
#define MEMO_H

#ifdef __cplusplus
extern "C" {
#endif

typedef struct CStore memo_store;
typedef struct CWatch memo_watch_handle;
typedef void (*memo_watch_callback)(const char *changes_json, void *user_data);

memo_store *memo_open(const char *data_dir);
void memo_close(memo_store *store);

char *memo_handle_json(const memo_store *store, const char *request);
void memo_string_free(char *text);

memo_watch_handle *memo_watch(const memo_store *store, memo_watch_callback callback, void *user_data);
void memo_watch_stop(memo_watch_handle *watch);

#ifdef __cplusplus
}
#endif

#endif
