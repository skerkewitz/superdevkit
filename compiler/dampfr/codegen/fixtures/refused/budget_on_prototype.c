/* A budget belongs to the definition. */
#include <dampf.h>

DAMPF_BUDGET(1000) void clear(void);

void clear(void)
{
}

void test_main(void)
{
    clear();
}
