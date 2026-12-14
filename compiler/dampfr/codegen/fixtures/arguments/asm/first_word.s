        .p816
        .smart  off
        .a16
        .i16
        .importzp dampf_ptr, _first_word__p
        .export _first_word
        .segment "C_first_word"
.proc _first_word
        .import _calls
        inc     _calls
        lda     z:_first_word__p
        sta     z:dampf_ptr
        lda     z:_first_word__p+2
        sta     z:dampf_ptr+2
        lda     [dampf_ptr]
        rtl
.endproc
