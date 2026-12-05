package dampf.backend;

/**
 * One C line's upper-bound contribution to a function's worst case in master cycles: cost per
 * visit times the block's maximum visits (the product of the rounds of all loops that contain
 * it); docs/timing.md.
 */
public record TopLine(String file, int line, String text, long worst) {
}
