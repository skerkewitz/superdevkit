package dampf.lir;

import dampf.target.MasterCycles;

/**
 * The header of a C line: a comment with the file, line number and source text. Its cost in
 * master cycles (best and worst case for the straight-line path through the line) is set by
 * whoever knows it and printed at the end ({@code [ 72 mc ]}, {@code [ 48-54 mc ]} when a
 * conditional branch on the line is counted not taken for the best case and taken for the worst,
 * or when an access through a pointer may go to faster or slower memory, {@code + calls} when
 * the line calls functions whose cycles are not included). A line with a label gets no cost: the
 * label lets a branch or jump enter past the earlier instructions.
 */
public final class LSourceLine implements LItem {
    private final String text;
    private MasterCycles.Range cycles;
    private boolean calls;

    public LSourceLine(String text) {
        this.text = text;
    }

    public String text() {
        return text;
    }

    /** The line's cost in master cycles, or null. */
    public MasterCycles.Range cycles() {
        return cycles;
    }

    public boolean calls() {
        return calls;
    }

    /** The line's cost, null for none. */
    public void setCycles(MasterCycles.Range cycles, boolean calls) {
        this.cycles = cycles;
        this.calls = calls;
    }
}
