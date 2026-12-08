        .p816
        .smart off

        .export _add

        .segment "C_add"
        .proc _add: near
; foo.c:1   void add(uint8_t a, uint8_t b) {
        lda     z:dampf_frame       ;                                                          28
        clc                         ;                                                          12
        adc     z:dampf_frame+1     ;                                                          28
        sta     z:dampf_frame+2     ;                                                          28
; foo.c:3   }
        rts                         ;                                                          40
        .endproc
