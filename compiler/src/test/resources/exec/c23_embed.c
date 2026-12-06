/* C23 #embed: the preprocessor inlines the named file as a comma-separated list of integer
 * constants. dampf reads the file through the same path search as #include; clang on the PC
 * with -std=c23 does the same. Each byte lands as one element of the initializer, so the two
 * builds see the same array. */
#include <stdint.h>

static const uint8_t data[] = {
#embed "c23_embed_data.bin"
};

uint8_t  d_first;
uint8_t  d_last;
uint8_t  d_count;
uint16_t d_sum;

void test_main(void)
{
    d_first = data[0];
    d_last = data[sizeof data / sizeof data[0] - 1];
    d_count = (uint8_t)(sizeof data);
    uint16_t sum = 0;
    for (uint8_t i = 0; i < sizeof data; i++) {
        sum = (uint16_t)(sum + data[i]);
    }
    d_sum = sum;
}
