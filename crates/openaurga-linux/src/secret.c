// Keeps one secret in the desktop's keyring, such as GNOME Keyring or KWallet, through libsecret.
// The library is loaded when needed, because not every computer has it.

#include <dlfcn.h>
#include <stddef.h>
#include <string.h>

enum { SCHEMA_NONE = 0, ATTRIBUTE_STRING = 0 };

// As in libsecret/secret-schema.h.
struct schema {
    const char *name;
    int flags;
    struct {
        const char *name;
        int type;
    } attributes[32];
    int reserved;
    void *reserved1, *reserved2, *reserved3, *reserved4, *reserved5, *reserved6, *reserved7;
};

static const struct schema SCHEMA = {
    .name = "io.github.yotoprules.OpenAurga",
    .flags = SCHEMA_NONE,
    .attributes = {{"use", ATTRIBUTE_STRING}},
};

typedef char *lookup_function(const struct schema *, void *cancel, void **error, ...);
typedef int store_function(const struct schema *, const char *collection, const char *label, const char *secret,
                           void *cancel, void **error, ...);
typedef void free_function(char *);
typedef void clear_function(void **error);

static void *library(void) {
    static void *opened;
    if (!opened)
        opened = dlopen("libsecret-1.so.0", RTLD_NOW | RTLD_LOCAL);
    return opened;
}

// Returns the length of the secret, 0 if there is none, or -1 if there is no working keyring.
int oa_secret_load(char *to, int size) {
    void *l = library();
    if (!l)
        return -1;
    lookup_function *lookup = (lookup_function *)dlsym(l, "secret_password_lookup_sync");
    free_function *release = (free_function *)dlsym(l, "secret_password_free");
    clear_function *clear = (clear_function *)dlsym(l, "g_clear_error");
    if (!lookup || !release || !clear)
        return -1;
    void *error = NULL;
    char *found = lookup(&SCHEMA, NULL, &error, "use", "passcodes", NULL);
    if (error) {
        clear(&error);
        return -1;
    }
    if (!found)
        return 0;
    int length = (int)strlen(found);
    if (length < size)
        memcpy(to, found, length + 1);
    else
        length = -1;
    release(found);
    return length;
}

int oa_secret_save(const char *secret) {
    void *l = library();
    if (!l)
        return 0;
    store_function *store = (store_function *)dlsym(l, "secret_password_store_sync");
    clear_function *clear = (clear_function *)dlsym(l, "g_clear_error");
    if (!store || !clear)
        return 0;
    void *error = NULL;
    int stored = store(&SCHEMA, NULL, "OpenAurga passcodes", secret, NULL, &error, "use", "passcodes", NULL);
    if (error)
        clear(&error);
    return stored;
}
