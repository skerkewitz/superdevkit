/* Calls between a prototype and the body: the arguments are converted to the parameter types the
   prototype names, and the result has the type it names. Each function is called here before its
   body, so a compiler that knows the types only from the body passes the argument as it is. */
#include <stdint.h>

enum mode { LEFT = -3, NONE = 0, RIGHT = 5 };
struct point { int16_t x; int16_t y; };

int32_t widened_negative;
int32_t widened_positive;
int32_t widened_unsigned;
int32_t widened_byte;
uint32_t widened_to_unsigned;
uint32_t widened_constant;
uint16_t narrowed_constant;
uint16_t narrowed_unsigned;
int16_t narrowed_signed;
int16_t narrowed_signed_constant;
int32_t mixed_result;
int32_t narrow_result_widened;
uint32_t narrow_result_unsigned;
uint16_t byte_result;
uint16_t negative_byte;
uint16_t lowest_byte;
uint8_t byte_equals;
uint8_t mode_constant;
uint8_t mode_chosen;
uint8_t mode_result;
uint8_t null_pointers;
int16_t element;
uint8_t stored;
int32_t generic_result;
int32_t nested_result;

int16_t minus_five = -5;
int16_t seven = 7;
uint16_t large = 0x8001;
int8_t minus_byte = -100;
uint32_t pattern = 0x123456F8;
uint8_t one = 1;

int32_t wide(int32_t x);
uint32_t wide_unsigned(uint32_t);               /* a prototype may leave the name out */
static uint16_t next(uint8_t x);
static int16_t halve(int8_t x);
static int32_t mixed(int8_t a, uint32_t b, int16_t c);
int8_t low_signed(int16_t x);
uint8_t low_unsigned(uint32_t x);
static uint16_t byte_of(int8_t x);
static uint8_t equals(int8_t x, uint16_t y);
static uint8_t mode_number(enum mode m);
static enum mode mode_of(uint8_t n);
static uint8_t is_null(const uint8_t *p, const struct point *q);
static int16_t pick(const int16_t values[4], uint8_t i);
static void put(uint8_t *p, uint8_t v);
static int32_t magnitude(int32_t x);

static const int16_t table[4] = { 10, -20, 30, -40 };
static struct point origin;

void test_main(void)
{
    /* wider parameters: the sign or zeros fill the new bits */
    widened_negative = wide(minus_five);
    widened_positive = wide(seven);
    widened_unsigned = wide(large);
    widened_byte = wide(minus_byte);
    widened_to_unsigned = wide_unsigned(minus_five);
    widened_constant = wide_unsigned(-2);

    /* narrower parameters: only the low bits arrive */
    narrowed_constant = next(300);
    narrowed_unsigned = next(pattern);
    narrowed_signed = halve(pattern);
    narrowed_signed_constant = halve(200);
    mixed_result = mixed(456, minus_byte, pattern);

    /* the result has the type of the prototype too */
    narrow_result_widened = low_signed(pattern);
    narrow_result_unsigned = low_signed(minus_five);
    byte_result = low_unsigned(minus_five);

    /* a negative constant of one byte: its high byte is not part of the argument */
    negative_byte = byte_of(-1);
    lowest_byte = byte_of(-128);
    byte_equals = equals(-1, 255) + 2 * equals(-128, 128) + 4 * equals(-1, 0xFFFF);

    mode_constant = mode_number(LEFT);
    mode_chosen = mode_number(one ? RIGHT : NONE);
    mode_result = mode_number(mode_of(257));
    null_pointers = is_null(0, &origin) + 2 * is_null(&one, 0) + 4 * is_null(&one, &origin);
    element = pick(table, 256 + 3);
    put(&stored, 0x1FF);

    generic_result = _Generic(minus_byte, int8_t: magnitude, default: wide)(minus_byte);
    nested_result = wide(low_signed(wide(low_unsigned(minus_five))));
}

int32_t wide(int32_t x)
{
    return x - 1;
}

uint32_t wide_unsigned(uint32_t x)
{
    return x / 2;
}

static uint16_t next(uint8_t x)
{
    return x + 1;
}

static int16_t halve(int8_t x)
{
    return x / 2;
}

static int32_t mixed(int8_t a, uint32_t b, int16_t c)
{
    return a + (int32_t)(b >> 8) + c;
}

int8_t low_signed(int16_t x)
{
    return x;
}

uint8_t low_unsigned(uint32_t x)
{
    return x;
}

static uint16_t byte_of(int8_t x)
{
    return (uint8_t)x;
}

static uint8_t equals(int8_t x, uint16_t y)
{
    return (uint8_t)x == y;
}

static uint8_t mode_number(enum mode m)
{
    return m == LEFT ? 1 : m == RIGHT ? 2 : 3;
}

static enum mode mode_of(uint8_t n)
{
    return n == 1 ? RIGHT : LEFT;
}

static uint8_t is_null(const uint8_t *p, const struct point *q)
{
    return p == 0 || q == 0;
}

static int16_t pick(const int16_t values[4], uint8_t i)
{
    return values[i];
}

static void put(uint8_t *p, uint8_t v)
{
    *p = v;
}

static int32_t magnitude(int32_t x)
{
    return x < 0 ? -x : x;
}
