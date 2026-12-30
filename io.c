// SPDX-License-Identifier: GPL-2.0-or-later
#include <lzma.h>
#include <stdint.h>
#include <stdlib.h>
#include <zip.h>

// Valve's raw streams often have no end marker. Require the caller's exact
// size.
int expand_lump(const uint8_t *data, size_t size, uint8_t *dest,
                size_t wanted) {
  if (size < 5)
    return 0;
  lzma_filter filters[] = {{LZMA_FILTER_LZMA1EXT, NULL},
                           {LZMA_VLI_UNKNOWN, NULL}};
  if (lzma_properties_decode(filters, NULL, data, 5) != LZMA_OK)
    return 0;
  lzma_options_lzma *opt = filters[0].options;
  opt->ext_flags = LZMA_LZMA1EXT_ALLOW_EOPM;
  lzma_set_ext_size(*opt, wanted);
  size_t in = 5, out = 0;
  // Each parallel call owns its own filters. Count codec overhead too:
  // at most four BSP decoders concurrently, each bounded to 68 MiB.
  int ok = opt->dict_size <= (1u << 26) &&
           lzma_raw_decoder_memusage(filters) <= (68u << 20) &&
           lzma_raw_buffer_decode(filters, NULL, data, &in, size, dest, &out,
                                  wanted) == LZMA_OK &&
           out == wanted;
  lzma_filters_free(filters, NULL);
  return ok;
}

typedef void (*receive)(void *, const char *, const uint8_t *, size_t);
int unpack(const void *bytes, size_t size, void *sink, receive push) {
  zip_source_t *src = zip_source_buffer_create(bytes, size, 0, NULL);
  if (!src)
    return 0;
  zip_t *z = zip_open_from_source(src, ZIP_RDONLY, NULL);
  if (!z) {
    zip_source_free(src);
    return 0;
  }
  zip_int64_t count = zip_get_num_entries(z, 0);
  int ok = count > 0 && count < 2048;
  size_t total = 0;
  for (int i = 0; ok && i < count; i++) {
    zip_stat_t st;
    if (zip_stat_index(z, i, 0, &st) || st.size > (1u << 26) ||
        (total += st.size) > (1u << 28)) {
      ok = 0;
      break;
    }
    zip_file_t *fp = zip_fopen_index(z, i, 0);
    if (!fp) {
      ok = 0;
      break;
    }
    uint8_t *tmp = malloc(st.size + 1);
    ok = tmp && zip_fread(fp, tmp, st.size + 1) == (zip_int64_t)st.size;
    if (zip_fclose(fp))
      ok = 0;
    if (ok)
      push(sink, st.name, tmp, st.size);
    free(tmp);
  }
  zip_discard(z);
  return ok;
}
