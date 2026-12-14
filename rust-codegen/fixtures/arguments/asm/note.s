        .p816
        .smart  off
        .a16
        .i16
        .importzp _note__x
        .export _note
        .segment "C_note"
.proc _note
        .import _seen
        sep     #$20
        .a8
        lda     _seen
        eor     z:_note__x
        sta     _seen
        rep     #$20
        .a16
        rtl
.endproc
