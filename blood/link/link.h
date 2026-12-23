#ifndef CADENCE_LINK_H
#define CADENCE_LINK_H

#include <stddef.h>
#include <stdint.h>

int32_t cadence_link_open(void);
int32_t cadence_link_send(const uint8_t *src, size_t len);
int32_t cadence_link_poll(uint8_t *dst, size_t cap);
void cadence_link_close(void);

#endif
