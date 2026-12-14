        .p816
        .smart  off
        .a16
        .i16
        .importzp _add_wide__a, _add_wide__b
        .export _add_wide
        .segment "C_add_wide"
.proc _add_wide
        ldx     z:_add_wide__a+2
        lda     z:_add_wide__b
        and     #$00FF
        cmp     #$0080
        bcc     @positive
        ora     #$FF00
@positive:
        clc
        adc     z:_add_wide__a
        rtl
.endproc
