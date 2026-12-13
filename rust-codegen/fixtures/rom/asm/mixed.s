; out[3] gets a share of each of the three rounds, as in body_only()
        .p816
        .smart  off
        .a16
        .i16
        .importzp _mixed__x, _mixed__locals
        .import _named_only, _out
        .export _mixed

        .segment "C_mixed"
.proc _mixed
        lda     #3
        sta     z:_mixed__locals+2
@loop:  lda     z:_mixed__x
        asl     a
        eor     _named_only
        sta     z:_mixed__x
        lsr     a
        lsr     a
        lsr     a
        lsr     a
        clc
        adc     _out+6
        sta     _out+6
        dec     z:_mixed__locals+2
        bne     @loop                   ; dampf: at most 3
        lda     z:_mixed__x
        rtl
.endproc
