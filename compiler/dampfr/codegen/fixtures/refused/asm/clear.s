        .p816
        .smart  off
        .a16
        .i16
        .importzp _clear__p, _clear__value
        .import _small, _next, _used
        .export _clear
        .segment "C_clear"
.proc _clear
        sep     #$20
        .a8
        lda     z:_clear__value
        sta     a:_small
        sta     a:_small+1
        sta     a:_small+2
        sta     a:_small+3
        sta     [_clear__p]
        lda     a:_used
        sta     a:_next+19
        rep     #$20
        .a16
        rtl
.endproc
