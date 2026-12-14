; The function of handler_reaches_assembly.c
        .p816
        .smart  off
        .a16
        .i16
        .importzp _twice__x
        .export _twice

        .segment "C_twice"
.proc _twice
        lda     z:_twice__x
        asl     a
        rtl
.endproc
