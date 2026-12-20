#pragma once

#include "tr_transfer.h"

#include <limits.h>
#include <pthread.h>
#include <time.h>

#define TR_MAX_PROBED_FOLDERS   64
#define TR_MAX_DOWNLOAD_TOKENS  8

typedef struct {
    bool in_use;
    char key[PATH_MAX];
    int active_count;
    uint64_t expires_at_ms;
} probed_folder_t;

typedef struct {
    bool in_use;
    char token[40];
    char full_path[PATH_MAX];
    char leaf_name[256];
    uint64_t size;
} tr_download_entry_t;

struct tr_transfer {
    pthread_mutex_t mu;
    probed_folder_t probed[TR_MAX_PROBED_FOLDERS];
    char clipboard_dir[PATH_MAX];
    tr_download_entry_t downloads[TR_MAX_DOWNLOAD_TOKENS];
    size_t download_next;
    char last_clip_file_path[PATH_MAX];
    uint64_t last_clip_file_size;
    time_t last_clip_file_mtime;
    bool has_last_clip_text;
    uint64_t last_clip_text_hash;
    size_t last_clip_text_len;
};

void tr_transfer_resolve_user_dir(const char *env_override, const char *subdir, char *out, size_t cap);
int tr_transfer_open_temp(const char *dir, char *out_temp_path, size_t out_cap);
bool tr_transfer_publish_file(const char *temp_path, const char *dir, const char *leaf,
                              char *out_path, size_t out_path_cap,
                              char *out_leaf, size_t out_leaf_cap);
void tr_transfer_ensure_staging_dir(char *out, size_t cap);
void tr_transfer_prune_staging(const char *drops_dir, time_t max_age_sec, const char *skip_name);
