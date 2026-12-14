package dampf.frontend;

import java.util.Locale;

/** A message about the source code, at an original source position. */
public record Diagnostic(Severity severity, SourcePos pos, String message, boolean subsetViolation) {
    public enum Severity { ERROR, WARNING, NOTE }

    public Diagnostic(Severity severity, SourcePos pos, String message) {
        this(severity, pos, message, false);
    }

    @Override
    public String toString() {
        return pos + ": " + severity.name().toLowerCase(Locale.ROOT) + ": " + message;
    }
}
