        .p816
        .smart  off
        .a16
        .i16
        .importzp _add_wide__a, _add_wide__b
        .export _add_wide
        .segment "C_add_wide"
.proc _add_wide
        ldx     #0
        lda     z:_add_wide__b
        and     #$00FF
        cmp     #$0080
        bcc     @positive
        ora     #$FF00
        dex
@positive:
        clc
        adc     z:_add_wide__a
        tay
        txa
        adc     z:_add_wide__a+2
        tax
        tya
        rtl
.endproc
