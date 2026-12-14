        .p816
        .smart off

        .export _table
        .importzp dampf_frame

        .segment "R_table"
_table: .word $0001, $0002, $0003, $0004

        .segment "BSS"
_buffer: .res 16

        .segment "DATA"
_init:  .byte $00, $FF, $42
