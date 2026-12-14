; Hand-crafted LIR sample: top-level equates, imports, exports.
        .p816
        .smart off

        .import dampf_mul16
        .importzp dampf_frame
        .export _multiply, _square

DONE_PORT = $21FB
WRMPYA = $4202

        .segment "C_multiply"
        .proc _multiply: near
        rts                         ;                                                          40
        .endproc

        .segment "C_square"
        .proc _square: near
        rts                         ;                                                          40
        .endproc
