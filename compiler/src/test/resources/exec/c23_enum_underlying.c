/* C23 enum with an explicit underlying type: `enum E : T { ... }` fixes the storage of enum
 * objects to T, regardless of how large the enumerators are. The Wide enum below is the test
 * that matters: its values all fit in one byte, but the `: uint16_t` forces two bytes. Without
 * the explicit type, dampf's auto-sizing (ADR-6FKZFDJ3) would pick 1 byte and the SNES global
 * would be 1 byte while clang's PC global would be 2, failing the exec comparison. Signed
 * and 32-bit widths are also covered. */
#include <stdint.h>

enum State : uint8_t  { ST_IDLE, ST_RUN = 100, ST_STOP = 200 };
enum Wide  : uint16_t { W_A = 1, W_B = 2, W_C = 3 };
enum Big   : uint32_t { B_LOW = 1, B_HIGH = 70000 };
enum Mood  : int8_t   { M_BAD = -3, M_OK = 0, M_GOOD = 5 };

uint16_t sz_state;
uint16_t sz_wide;
uint16_t sz_big;
uint16_t sz_mood;

uint8_t  v_run;
uint8_t  v_stop;
uint16_t v_wide_c;
uint32_t v_big_high;
int8_t   v_mood_bad;
int8_t   v_mood_good;

enum State state_var;
enum Wide  wide_var;
enum Big   big_var;
enum Mood  mood_var;

uint8_t  read_state;
uint16_t read_wide;
uint32_t read_big;
int8_t   read_mood;

void test_main(void)
{
    sz_state = (uint16_t)sizeof(enum State);
    sz_wide = (uint16_t)sizeof(enum Wide);
    sz_big = (uint16_t)sizeof(enum Big);
    sz_mood = (uint16_t)sizeof(enum Mood);

    v_run = (uint8_t)ST_RUN;
    v_stop = (uint8_t)ST_STOP;
    v_wide_c = (uint16_t)W_C;
    v_big_high = (uint32_t)B_HIGH;
    v_mood_bad = (int8_t)M_BAD;
    v_mood_good = (int8_t)M_GOOD;

    state_var = ST_STOP;
    wide_var = W_C;
    big_var = B_HIGH;
    mood_var = M_BAD;
    read_state = (uint8_t)state_var;
    read_wide = (uint16_t)wide_var;
    read_big = (uint32_t)big_var;
    read_mood = (int8_t)mood_var;
}
