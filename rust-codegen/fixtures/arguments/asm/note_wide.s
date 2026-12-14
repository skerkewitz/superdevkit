        .p816
        .smart  off
        .a16
        .i16
        .importzp _note__x
        .export _note
        .segment "C_note"
.proc _note
        .import _seen
        lda     _seen
        eor     #$0101
        sta     _seen
        rtl
.endproc
