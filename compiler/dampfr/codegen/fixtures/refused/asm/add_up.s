        .p816
        .smart  off
        .a16
        .i16
        .import _a, _b, _c, _d, _history, _place, _sum
        .export _add_up
        .segment "C_add_up"
.proc _add_up
        lda     a:_history+11
        and     #$00FF
        clc
        adc     a:_a
        clc
        adc     a:_b
        clc
        adc     a:_c
        clc
        adc     a:_d
        sta     a:_sum
        stz     a:_sum+2
        lda     a:_place+4
        and     #$00FF
        clc
        adc     a:_sum
        sta     a:_sum
        rtl
.endproc
