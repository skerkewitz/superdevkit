        .p816
        .smart  off
        .a16
        .i16
        .importzp _bits__x
        .export _bits
        .segment "C_bits"
.proc _bits
        ldy     #0
        ldx     #16
@loop:  lsr     z:_bits__x
        bcc     @zero
        iny
@zero:  dex
        bne     @loop                   ; dampf: at most 8
        tya
        rtl
.endproc
