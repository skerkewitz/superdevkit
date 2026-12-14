        .p816
        .smart  off
        .a16
        .i16
        .importzp _first_word__p
        .export _first_word
        .segment "C_first_word"
.proc _first_word
        .import _calls
        inc     _calls
        lda     #0
        rtl
.endproc
