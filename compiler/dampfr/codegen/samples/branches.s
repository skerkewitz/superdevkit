        .p816
        .smart off

        .export _loop

        .segment "C_loop"
        .proc _loop: near
        lda     #$00                ;                                                          18
        tax                         ;                                                          12
L1:
        inx                         ;                                                          12
        cpx     #$0A                ;                                                          18
        bne     L1                  ;                                                       12/18
        rts                         ;                                                          40
        .endproc
