        .p816
        .smart  off
        .a16
        .i16
        .importzp _half__x
        .export _half
        .segment "C_half"
.proc _half
        lda     z:_half__x
        cmp     #$8000                  ; the sign, for the shift
        ror     a
        rtl
.endproc
