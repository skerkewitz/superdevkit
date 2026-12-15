/* Exec test for the loads that Licm moves out of a loop, and the ones it must leave in it.
 *
 * A load may leave its loop only when nothing in the loop can write what it reads: here a call
 * of a function that writes the global is such a write, in the loop's body and in its head (the
 * loop's condition). Moved before the loop, the load would read the global once, and the sums
 * and counts below would be wrong.
 *
 * A load outside the loop's head runs only when the loop runs. Moved before the loop it runs
 * always, so it may only read a global, or a known place of a local: not through a pointer the
 * caller passes (it may point at a register of the hardware, where a read changes something),
 * nor at an unknown place of a local array. Those keep the same results either way; the
 * comparison of dampfr's code with dampf's holds both compilers to the same decisions. */
#include <stdint.h>

int16_t counter;
uint8_t steps;
int16_t table[8] = {3, 1, 4, 1, 5, 9, 2, 6};
int16_t limit = 7;
uint8_t bytes[8] = {2, 7, 1, 8, 2, 8, 1, 8};

int16_t out_body, out_head, out_pointer, out_exact, out_head_pointer, out_local, out_global, out_known;
uint8_t out_count;

/* Writes the global the loops below read. Two call sites and too big to be inlined (more than
 * Inline.SMALL instructions), so the loops keep a call. */
static void bump(uint8_t by) {
    for (uint8_t i = 0; i < by; i++) {
        counter = (int16_t)(counter + table[i & 7]);
        if (counter > 1000) {
            counter = (int16_t)(counter - 1000);
        }
        if ((counter & 1) != 0) {
            steps++;
        } else {
            steps = (uint8_t)(steps + 2);
        }
        switch (steps & 7) {
        case 0: counter = (int16_t)(counter ^ 0x55); break;
        case 1: counter = (int16_t)(counter + 7); break;
        case 2: counter = (int16_t)(counter - 3); break;
        case 3: counter = (int16_t)(counter + table[steps & 7]); break;
        case 4: counter = (int16_t)(counter - table[(steps >> 1) & 7]); break;
        case 5: counter = (int16_t)(counter ^ table[(steps + 3) & 7]); break;
        case 6: counter = (int16_t)(counter + (counter >> 3)); break;
        default: counter = (int16_t)(counter | 1); break;
        }
        if (counter < 0) {
            counter = (int16_t)-counter;
        }
    }
}

/* the load of counter in the loop's body, a call after it */
static int16_t body_load_past_call(uint8_t n) {
    int16_t s = 0;
    for (uint8_t i = 0; i < n; i++) {
        s = (int16_t)(s + counter);
        bump(1);
    }
    return s;
}

/* the load of counter in the loop's condition, the call in the body */
static uint8_t head_load_past_call(void) {
    uint8_t rounds = 0;
    while (counter < 40 && rounds < 30) {
        bump(1);
        rounds++;
    }
    return rounds;
}

/* through a pointer, outside the head: stays */
static int16_t pointer_load(const int16_t *p, uint8_t n) {
    int16_t s = 0;
    for (uint8_t i = 0; i < n; i++) {
        s = (int16_t)(s + *p);
    }
    return s;
}

/* through a pointer at a known offset, outside the head: stays */
static int16_t pointer_exact_load(const int16_t *p, uint8_t n) {
    int16_t s = 0;
    for (uint8_t i = 0; i < n; i++) {
        s = (int16_t)(s + p[3]);
    }
    return s;
}

/* through a pointer, in the head: moves */
static uint8_t head_pointer_load(const int16_t *bound) {
    uint8_t i = 0;
    while (i < *bound) {
        i++;
    }
    return i;
}

/* a local array at a place the loop does not know, outside the head: stays */
static int16_t local_unknown_place(uint8_t k, uint8_t n) {
    uint8_t a[4];
    a[0] = bytes[0];
    a[1] = bytes[1];
    a[2] = bytes[2];
    a[3] = bytes[3];
    int16_t s = 0;
    for (uint8_t i = 0; i < n; i++) {
        s = (int16_t)(s + a[k & 3]);
    }
    return (int16_t)(s + a[(uint8_t)(k + 1) & 3]);
}

/* a global array at a place the loop does not know, outside the head: moves */
static int16_t global_unknown_place(uint8_t k, uint8_t n) {
    int16_t s = 0;
    for (uint8_t i = 0; i < n; i++) {
        s = (int16_t)(s + bytes[k & 7]);
    }
    return s;
}

/* a local array at a known place, outside the head: moves (the store at an unknown place before
 * the loop keeps the value from being passed on to the load without it) */
static int16_t local_known_place(uint8_t k, uint8_t n) {
    uint8_t a[4];
    a[0] = bytes[4];
    a[1] = bytes[5];
    a[2] = bytes[6];
    a[3] = bytes[7];
    a[k & 3] = 9;
    int16_t s = 0;
    for (uint8_t i = 0; i < n; i++) {
        s = (int16_t)(s + a[2]);
    }
    return (int16_t)(s + a[1]);
}

void test_main(void) {
    counter = 1;
    out_body = body_load_past_call(9);
    counter = 2;
    out_count = head_load_past_call();
    out_head = counter;
    out_pointer = (int16_t)(pointer_load(&table[2], 5) + pointer_load(&limit, 0));
    out_exact = (int16_t)(pointer_exact_load(table, 6) + pointer_exact_load(&table[4], 0));
    out_head_pointer = (int16_t)(head_pointer_load(&limit) + head_pointer_load(&table[1]));
    out_local = (int16_t)(local_unknown_place(5, 4) + local_unknown_place(2, 0));
    out_global = (int16_t)(global_unknown_place(5, 4) + global_unknown_place(3, 0));
    out_known = (int16_t)(local_known_place(1, 3) + local_known_place(2, 0));
}
