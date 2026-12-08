        .p816
        .smart off

        .export _mixed_widths

        .segment "C_mixed"
        .proc _mixed_widths: near
        rep     #$20                ;                                                          18
        lda     #$1234              ;                                                          18
        sta     z:dampf_frame       ;                                                          28
        sep     #$20                ;                                                          18
        lda     #$42                ;                                                          12
        sta     z:dampf_frame+2     ;                                                          20
        rep     #$20                ;                                                          18
        rts                         ;                                                          40
        .endproc
