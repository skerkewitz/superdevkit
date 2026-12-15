; The function of asm_sound.c, written by hand (DAMPF_ASM): it starts the SPC700 with a driver of
; its own if it does not run yet, sends it a byte and returns its answer. The I/O registers are in
; bank $00: with DBR = $7E only a long address reaches them.

        .p816
        .smart  off
        .a16
        .i16
        .importzp _spc_answer__v
        .export _spc_answer

APUIO0  = $002140
APUIO1  = $002141
APUIO2  = $002142
APUIO3  = $002143
SIZE    = 22                            ; the driver's bytes

; uint8_t spc_answer(uint8_t v)
        .segment "C_spc_answer"
.proc _spc_answer
        sep     #$20
        .a8
        lda     f:APUIO3
        cmp     #$5A
        beq     @send                   ; the driver runs
@ready0:
        lda     f:APUIO0                ; the boot code says $BBAA when it is ready
        cmp     #$AA
        bne     @ready0                 ; dampf: at most 255
@ready1:
        lda     f:APUIO1
        cmp     #$BB
        bne     @ready1                 ; dampf: at most 255
        lda     #$00
        sta     f:APUIO2
        lda     #$02
        sta     f:APUIO3                ; one block to $0200
        lda     #1
        sta     f:APUIO1
        lda     #$CC
        sta     f:APUIO0                ; its kick
@kick:  cmp     f:APUIO0
        bne     @kick                   ; dampf: at most 255
        ldx     #0
@byte:  lda     f:driver,x
        sta     f:APUIO1
        txa
        sta     f:APUIO0                ; the byte's index
@echo:  cmp     f:APUIO0
        bne     @echo                   ; dampf: at most 255
        inx
        cpx     #SIZE
        bne     @byte                   ; dampf: at most 22
        lda     #$00
        sta     f:APUIO2
        lda     #$02
        sta     f:APUIO3
        lda     #0
        sta     f:APUIO1
        lda     #SIZE + 2
        sta     f:APUIO0                ; the jump to $0200
@runs:  lda     f:APUIO3
        cmp     #$5A
        bne     @runs                   ; dampf: at most 255
@send:  lda     f:APUIO0
        inc     a
        xba                             ; the kick, kept in B
        lda     z:_spc_answer__v
        sta     f:APUIO1
        xba
        sta     f:APUIO0
@wait:  cmp     f:APUIO0
        bne     @wait                   ; dampf: at most 255
        lda     f:APUIO1                ; the answer
        rep     #$20
        .a16
        rtl                             ; A's high byte is whatever it was

; the driver, at $0200 of the audio RAM; it says $5A on port 3 when it runs (asm_sound.c has it with
; its instructions)
driver: .byte   $E4, $F4, $8F, $5A, $F7, $64, $F4, $F0, $FC, $E4, $F5
        .byte   $48, $A5, $BC, $C4, $F5, $E4, $F4, $C4, $F4, $2F, $EF
.endproc
