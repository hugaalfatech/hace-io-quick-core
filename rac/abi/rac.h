#ifndef RAC_H
#define RAC_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef uint16_t jid_t;
typedef uint32_t rac_level_t;

#define RAC_LEVEL_RACI   1
#define RAC_LEVEL_RACIN  2
#define RAC_LEVEL_RACEX  3

// 64-byte fixed header (aligned)
typedef struct __attribute__((aligned(16))) {
    // Identity
    uint64_t meid;
    uint16_t fan;
    uint16_t flags;
    uint32_t schema_id;

    // Authority
    uint64_t ara_mask;

    // Routing
    uint32_t rac_level;
    uint32_t seal_state;

    // Execution
    uint64_t execution_id;
    uint64_t hlc;

    // Payload
    uint32_t payload_len;
    uint32_t payload_offset;
    uint64_t payload_ptr;
} RacEnvelope;

// ===== High-level =====
int32_t rac_fan_call(const char* alias, const uint8_t* payload, uint32_t len);
int32_t rac_call_uri(const char* rac_uri, const uint8_t* payload, uint32_t len);

// ===== Low-level =====
int32_t rac_execute_raci(jid_t jid, const uint8_t* payload, uint32_t len);
int32_t rac_execute_racin(RacEnvelope* env);

// ===== Shared memory =====
int32_t rac_shm_write(const uint8_t* data, uint32_t len, uint32_t* out_offset);
uint8_t* rac_shm_ptr(uint32_t offset);

// ===== Resolver =====
jid_t rac_resolve_alias(const char* alias);
jid_t rac_resolve_uri(const char* rac_uri);

// ===== Init =====
int32_t rac_init(const char* jid_table_path);
int32_t rac_start_watch(const char* route_path);

#ifdef __cplusplus
}
#endif

#endif
