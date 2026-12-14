        .p816
        .smart  off
        .a16
        .i16
        .importzp _lowest__x
        .export _lowest
        .segment "C_lowest"
.proc _lowest
        ldx     #$FFFF
@next:  inx
        lsr     z:_lowest__x
        bcc     @next                   ; dampf: at most 16
        txa
        rtl
.endproc
