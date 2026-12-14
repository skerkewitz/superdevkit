        .p816
        .smart  off
        .a16
        .i16
        .importzp _add__p, _add__x, _low__k
        .import _total, _big, _named_only, _table
        .export _add, _low

        .segment "C_add"
.proc _add
        ldy     #0
        lda     [_add__p],y
        and     #$00FF
        clc
        adc     z:_add__x
        clc
        adc     _total
        sta     _total
        lda     _big+5
        and     #$00FF
        clc
        adc     _total
        sta     _total
        rtl
.endproc

        .segment "C_low"
.proc _low
        lda     z:_low__k
        and     #3
        asl     a
        tax
        lda     f:_table,x
        clc
        adc     _named_only
        rtl
.endproc
