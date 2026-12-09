#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include "memo.h"

static atomic_int events;

static void on_change(const char *changes_json, void *user_data) {
    if (strstr(changes_json, "\"changed\"") && user_data == &events) {
        atomic_fetch_add(&events, 1);
    }
}

static void expect(int condition, const char *what) {
    if (!condition) {
        fprintf(stderr, "failed: %s\n", what);
        exit(1);
    }
}

static int replies_with(memo_store *store, const char *request, const char *needle) {
    char *reply = memo_handle_json(store, request);
    int found = strstr(reply, needle) != NULL;
    if (!found) {
        fprintf(stderr, "reply to %s: %s\n", request, reply);
    }
    memo_string_free(reply);
    return found;
}

int main(void) {
    char dir[] = "/tmp/memo-c-XXXXXX";
    expect(mkdtemp(dir) != NULL, "temp dir");
    memo_store *store = memo_open(dir);
    expect(store != NULL, "memo_open");

    memo_watch_handle *watch = memo_watch(store, on_change, &events);
    expect(watch != NULL, "memo_watch");

    expect(replies_with(store, "{\"op\":\"create_workspace\",\"name\":\"work\"}", "\"name\":\"work\""), "create");
    expect(replies_with(store, "{\"op\":\"add_todo\",\"workspace\":\"work\",\"text\":\"Pay rent\"}", "\"priority\":\"medium\""), "add");
    expect(replies_with(store, "{\"op\":\"todos\",\"workspace\":\"nope\"}", "\"code\":\"not_found\""), "error reply");
    expect(replies_with(store, "not json", "\"code\":\"invalid_argument\""), "invalid request");

    for (int i = 0; i < 100 && atomic_load(&events) == 0; i++) {
        usleep(100000);
    }
    expect(atomic_load(&events) > 0, "watch callback");

    memo_watch_stop(watch);
    memo_close(store);
    puts("c abi ok");
    return 0;
}
