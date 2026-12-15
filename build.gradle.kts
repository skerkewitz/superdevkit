import java.io.ByteArrayOutputStream

// The version of the whole kit (ADR-6F3CJT1P): milestone N is 0.N.0. dampf --version and
// superdevkit --version print it. `./gradlew installDist` writes the distribution in the shape of a
// release (ADR-6F60Z9QJ) to build/install/superdevkit: bin/ (dampf, superdevkit), java/, include/.
// `./gradlew releaseZip` adds the Java runtime and raylib and writes the zip of this system.
allprojects {
    group = "superdevkit"
    version = "0.12.1"
    repositories {
        // Google's mirror of Maven Central first: Central often refuses GitHub's runners with
        // "429 Too Many Requests". Central is asked only for what the mirror does not have.
        maven("https://maven-central.storage-download.googleapis.com/maven2/") { name = "MavenCentralMirror" }
        mavenCentral()
    }
}

// compiler/dampfr/: dampfr, the Rust compiler. One Cargo workspace with one target/ and four crates:
// frontend/, mir/, codegen/ (its program is the command, dampfr) and emu/. The tasks below compare it
// with dampf.
val dampfrWorkspace = layout.projectDirectory.dir("compiler/dampfr")

// compiler/dampfr/emu/: the Rust port of dampf's SNES emulator (Track B); dampfrEmuDiff, below, compares the two.
val dampfrEmuDir = dampfrWorkspace.dir("emu")

// What a task of dampfr needs of Rust: Cargo, or with "clippy" that too. Without it the task is skipped, so
// that a build of the Java side needs no Rust. In CI (GitHub sets CI=true) that is an error: the checks
// would be gone and nobody would see it.
val inCi = providers.environmentVariable("CI").getOrElse("") !in listOf("", "false")

fun cargoAvailable(vararg tool: String): Boolean {
    val command = listOf("cargo", *tool, "--version")
    // (a program that is not there is an exception, one that ends with an error is not)
    val found = runCatching {
        ProcessBuilder(command).directory(dampfrWorkspace.asFile).redirectErrorStream(true)
            .redirectOutput(ProcessBuilder.Redirect.DISCARD).start().waitFor() == 0
    }.getOrDefault(false)
    if (!found && inCi) {
        val problem = "`${command.joinToString(" ")}` does not run, and in CI (CI is set) dampfr's tasks may not be skipped"
        logger.error(problem)   // (Gradle only says that it could not evaluate onlyIf)
        throw GradleException(problem)
    }
    return found
}

val dampfrEmulatorBuild = tasks.register<Exec>("dampfrEmulatorBuild") {
    group = "verification"
    description = "Builds dampfr's SNES emulator (cargo build --release)."
    workingDir = dampfrEmuDir.asFile
    commandLine("cargo", "build", "--release")
    onlyIf { cargoAvailable() }
}

// Cargo in dampfr's workspace, all it prints in a file: its exit code
fun cargo(log: File, vararg arguments: String, environment: Map<String, String> = mapOf()): Int {
    log.parentFile.mkdirs()
    val process = ProcessBuilder("cargo", *arguments).directory(dampfrWorkspace.asFile)
        .redirectErrorStream(true).redirectOutput(log)
    process.environment() += environment + ("CARGO_TERM_COLOR" to "never")
    return process.start().waitFor()
}

// all that the unit tests and clippy read: the workspace, and what it includes or opens of dampf
fun dampfrSources() = files(
    fileTree(dampfrWorkspace) { exclude("target/**", "**/*.class", "**/*.md") },
    "compiler/dampf/src/main/resources", execDir)

// the version of the Rust that Cargo uses here, "" without one
val rustVersion = provider {
    runCatching {
        ProcessBuilder("rustc", "--version").directory(dampfrWorkspace.asFile).start()
            .inputStream.bufferedReader().readText().split(" ")[1]
    }.getOrDefault("")
}

// dampfrTest: the unit tests of the four crates, in a debug build: there Rust checks every calculation for
// an overflow, which the release build that the other tasks run does not.
val dampfrTest = tasks.register("dampfrTest") {
    val log = layout.buildDirectory.file("dampfrTest/output.txt")
    group = "verification"
    description = "Runs dampfr's unit tests in a debug build (cargo test)"
    inputs.files(dampfrSources())
    inputs.property("rust", rustVersion)
    outputs.file(log)
    onlyIf { cargoAvailable() }
    doLast {
        val exit = cargo(log.get().asFile, "test", "--workspace", "--no-fail-fast")
        val lines = log.get().asFile.readLines()
        val failed = lines.filter { it.startsWith("test ") && it.endsWith("FAILED") }.map { it.split(" ")[1] }
        println()
        if (exit == 0 || failed.isNotEmpty()) {
            println("dampfrTest: ${lines.count { it.startsWith("test ") && it.endsWith(" ok") }} unit tests passed, ${failed.size} failed")
        }
        if (exit != 0) {
            lines.filterNot { it.startsWith("test ") && it.endsWith(" ok") }.forEach { println(it) }
            throw GradleException("dampfrTest: " +
                if (failed.isEmpty()) "cargo test failed (exit $exit); see above" else "${failed.size} unit test(s) failed: ${failed.joinToString()}")
        }
    }
}

// dampfrClippy: Rust's own checker over the programs and the tests; a warning fails the build, as javac's do.
// The rules are in compiler/dampfr/Cargo.toml. Every Rust brings new ones, so they count in the version of
// compiler/dampfr/rust-toolchain.toml only, which CI uses; another Rust on this machine just prints its warnings.
val dampfrClippy = tasks.register("dampfrClippy") {
    val log = layout.buildDirectory.file("dampfrClippy/output.txt")
    group = "verification"
    description = "Checks dampfr's code with clippy"
    inputs.files(dampfrSources())
    inputs.property("rust", rustVersion)
    inputs.property("ci", inCi)
    outputs.file(log)
    onlyIf { cargoAvailable("clippy") }
    doLast {
        val pinned = Regex("channel = \"(.*)\"").find(dampfrWorkspace.file("rust-toolchain.toml").asFile.readText())!!.groupValues[1]
        val version = rustVersion.get()
        val strict = inCi || version == pinned
        val exit = cargo(log.get().asFile, "clippy", "--workspace", "--all-targets",
            *(if (strict) arrayOf("--", "-D", "warnings") else arrayOf()))
        val lines = log.get().asFile.readLines()
        println()
        if (exit == 0 && lines.none { it.startsWith("warning") }) {
            println("dampfrClippy: no warnings (Rust $version)")
            return@doLast
        }
        lines.forEach { println(it) }
        if (exit != 0) {
            throw GradleException("dampfrClippy: clippy reports the above")
        }
        println("dampfrClippy: Rust $version is not the $pinned of rust-toolchain.toml, so these warnings do not fail the build")
    }
}

subprojects {
    plugins.withId("java") {
        tasks.named("check") { dependsOn(dampfrTest, dampfrClippy) }
    }
}

// The gates below run both compilers on a hundred programs or more, each program in a process of its own.
// Java's start is most of that time, so these short runs use only the first of the JVM's two compilers and
// the simplest garbage collector: a quarter of the processor time for the same output.
val javaForOneProgram = listOf("java", "-XX:TieredStopAtLevel=1", "-XX:+UseSerialGC")

/** What work makes of each item, in their order; as many at once as there are processors. */
fun <T, R> inParallel(items: List<T>, work: (T) -> R): List<R> {
    val workers = java.util.concurrent.Executors.newFixedThreadPool(Runtime.getRuntime().availableProcessors())
    try {
        return items.map { workers.submit(java.util.concurrent.Callable { work(it) }) }.map { it.get() }
    } finally {
        workers.shutdownNow()
    }
}

/** Runs a program whose output goes to the file out; its exit code and what it wrote to standard error. */
fun runInto(out: File, command: List<String>): Pair<Int, String> {
    val process = ProcessBuilder(command).redirectOutput(out).start()
    val errors = process.errorStream.readBytes().toString(Charsets.UTF_8)
    return process.waitFor() to errors
}

// compiler/dampfr/mir/: the Rust port of dampf's MIR text printer and interpreter (Track C). Two diff
// harnesses cross-check dampfr against Java on every exec test — `dampfrMirTextDiff`
// compares the MIR text (`dampf.tools.Mir` vs `dampfr-mir mir`), `dampfrMirRunDiff` compares the
// final globals after the interpreter runs (`MirRunner`-shape vs `dampfr-mir run`). Both are gated
// on `compiler/dampfr/mir/known-passing.txt` so a listed test must match or the task fails, while a test
// not yet listed is reported informationally. Skipped on machines without Rust so Java-only
// builds stay green.
val dampfrMirDir = dampfrWorkspace.dir("mir")
val execDir = file("compiler/dampf/src/test/resources/exec")

fun registerDampfrMirDiff(
    taskName: String,
    dampfrSubcommand: String,
    javaDriver: String,
    outputDirName: String,
    descriptionText: String,
    knownPassingFileName: String = "known-passing.txt",
    java: List<String> = javaForOneProgram,
) = tasks.register(taskName) {
    group = "verification"
    description = descriptionText
    val knownPassingFile = dampfrMirDir.file(knownPassingFileName).asFile
    val classpathRoots = listOf(
        rootProject.file("compiler/dampf/build/classes/java/main"),
        rootProject.file("compiler/dampf/build/resources/main"),
    )
    inputs.dir(dampfrMirDir.dir("src"))
    inputs.file(dampfrMirDir.file("Cargo.toml"))
    inputs.dir(rootProject.file("compiler/dampfr/frontend/src"))
    inputs.file(rootProject.file("compiler/dampfr/frontend/Cargo.toml"))
    inputs.file(dampfrWorkspace.file("Cargo.toml"))
    inputs.file(dampfrMirDir.file("java-side/$javaDriver.java"))
    inputs.file(knownPassingFile)
    inputs.files(execDir.listFiles { f -> f.name.endsWith(".c") })
    outputs.dir(layout.buildDirectory.dir(outputDirName))
    dependsOn(":dampf:compileJava", ":dampf:processResources")
    onlyIf { cargoAvailable() }
    doLast {
        val dampfrMirDirFile = dampfrMirDir.asFile
        val cargoStatus = ProcessBuilder("cargo", "build", "--release")
            .directory(dampfrMirDirFile).inheritIO().start().waitFor()
        if (cargoStatus != 0) {
            throw GradleException("cargo build --release failed (exit $cargoStatus)")
        }
        val dampfrBin = dampfrWorkspace.asFile.resolve("target/release/dampfr-mir")
        if (!dampfrBin.canExecute()) {
            throw GradleException("dampfr binary not found at $dampfrBin")
        }

        val gradleCaches = file(System.getProperty("user.home")).resolve(".gradle/caches")
        val antlr = fileTree(gradleCaches) { include("**/antlr4-runtime-*.jar") }.files.firstOrNull()
            ?: throw GradleException("antlr4-runtime jar not in ~/.gradle/caches")
        val cp = (classpathRoots + antlr).joinToString(File.pathSeparator) { it.absolutePath }

        val javaSideDir = dampfrMirDirFile.resolve("java-side")
        val javaSideClass = javaSideDir.resolve("$javaDriver.class")
        val javaSideSrc = javaSideDir.resolve("$javaDriver.java")
        if (!javaSideClass.exists() || javaSideClass.lastModified() < javaSideSrc.lastModified()) {
            val javacStatus = ProcessBuilder("javac", "-cp", cp, "-d", javaSideDir.absolutePath, javaSideSrc.absolutePath)
                .inheritIO().start().waitFor()
            if (javacStatus != 0) {
                throw GradleException("javac on $javaDriver.java failed (exit $javacStatus)")
            }
        }

        val known = knownPassingFile.readLines().map { it.trim() }.filter { it.isNotBlank() && !it.startsWith("#") }.toSet()
        val tests = execDir.listFiles { f -> f.name.endsWith(".c") }!!.sortedBy { it.name }
        val outDir = layout.buildDirectory.dir(outputDirName).get().asFile
        outDir.mkdirs()

        val passed = mutableListOf<String>()
        val skipped = mutableListOf<String>()
        val failedKnown = mutableListOf<Pair<String, String>>()
        val failedOther = mutableListOf<Pair<String, String>>()
        val newlyPassing = mutableListOf<String>()

        val kitInclude = rootProject.file("lib/include").absolutePath
        val runs = inParallel(tests) { c ->
            val name = c.nameWithoutExtension
            runInto(outDir.resolve("$name.dampfr.txt"),
                listOf(dampfrBin.absolutePath, dampfrSubcommand, "-I", kitInclude, c.absolutePath)) to
                runInto(outDir.resolve("$name.java.txt"), java +
                    listOf("-cp", "${javaSideDir.absolutePath}${File.pathSeparator}$cp", javaDriver, c.absolutePath, kitInclude))
        }
        for ((c, ran) in tests.zip(runs)) {
            val name = c.nameWithoutExtension
            val dampfrOut = outDir.resolve("$name.dampfr.txt")
            val javaOut = outDir.resolve("$name.java.txt")
            val (rc, rerr) = ran.first
            val (jc, jerr) = ran.second

            when {
                // Both sides skip (exit 2): this test is outside the current slice; silently skip.
                rc == 2 && jc == 2 -> skipped += name
                // Java skipped, dampfr didn't — a divergence worth flagging.
                rc == 0 && jc == 2 -> {
                    val msg = "java skipped, dampfr produced output; java stderr: ${jerr.lines().firstOrNull()?.take(200) ?: ""}"
                    if (name in known) failedKnown += name to msg else failedOther += name to msg
                }
                // Hard failure on either side.
                rc != 0 && rc != 2 -> {
                    val msg = "dampfr-mir exit $rc: ${rerr.lines().firstOrNull()?.take(200) ?: ""}"
                    if (name in known) failedKnown += name to msg else failedOther += name to msg
                }
                jc != 0 && jc != 2 -> {
                    val msg = "$javaDriver exit $jc: ${jerr.lines().firstOrNull()?.take(200) ?: ""}"
                    if (name in known) failedKnown += name to msg else failedOther += name to msg
                }
                // dampfr skipped, Java didn't — expected while the Rust port is growing.
                rc == 2 && jc == 0 -> {
                    skipped += name
                    if (name in known) {
                        val msg = "dampfr skipped: ${rerr.lines().firstOrNull()?.take(200) ?: ""}"
                        failedKnown += name to msg
                    }
                }
                // Both ran to completion — compare byte-for-byte.
                rc == 0 && jc == 0 -> {
                    if (dampfrOut.readBytes().contentEquals(javaOut.readBytes())) {
                        passed += name
                        if (name !in known) newlyPassing += name
                    } else {
                        val diff = ProcessBuilder("diff", "-u", javaOut.absolutePath, dampfrOut.absolutePath)
                            .redirectOutput(outDir.resolve("$name.diff.txt")).redirectErrorStream(true).start()
                        diff.waitFor()
                        val msg = "mismatch (see build/$outputDirName/$name.diff.txt)"
                        if (name in known) failedKnown += name to msg else failedOther += name to msg
                    }
                }
            }
        }

        println()
        println("$taskName: ${passed.size} of ${tests.size} tests match byte-for-byte.")
        println("  known-passing (must stay green): ${passed.count { it in known }} of ${known.size}")
        println("  both skipped (outside this slice): ${skipped.size}")
        if (newlyPassing.isNotEmpty()) {
            println("  newly passing (add to known-passing.txt): ${newlyPassing.size}")
            newlyPassing.sorted().forEach { println("    + $it") }
        }
        if (failedOther.isNotEmpty()) {
            println("  not yet passing (${failedOther.size}):")
            failedOther.sortedBy { it.first }.forEach { (n, m) -> println("    - $n  $m") }
        }
        if (failedKnown.isNotEmpty()) {
            println()
            println("REGRESSED known-passing tests (${failedKnown.size}):")
            failedKnown.sortedBy { it.first }.forEach { (n, m) -> println("    * $n  $m") }
            throw GradleException("$taskName: ${failedKnown.size} regression(s) in known-passing tests")
        }
        val missing = known - passed.toSet()
        if (missing.isNotEmpty()) {
            throw GradleException("$taskName: known-passing tests not found or passed: ${missing.sorted()}")
        }
    }
}

val dampfrMirTextDiff = registerDampfrMirDiff(
    taskName = "dampfrMirTextDiff",
    dampfrSubcommand = "mir",
    javaDriver = "MirText",
    outputDirName = "dampfrMirTextDiff",
    descriptionText = "Diffs dampfr-mir's MIR text against dampf.mir.Printer on every exec test",
)

val dampfrMirRunDiff = registerDampfrMirDiff(
    taskName = "dampfrMirRunDiff",
    dampfrSubcommand = "run",
    javaDriver = "MirGlobals",
    outputDirName = "dampfrMirRunDiff",
    descriptionText = "Diffs dampfr-mir's final globals against dampf's MIR interpreter on every exec test",
    // Tests that both sides lower + analyse identically but whose interpret loop busy-waits
    // for a hardware interrupt (interrupts.c, context_copies.c) exit 2 on both sides; they
    // stay listed in `known-passing.txt` (text/opt/ranges) but not here.
    knownPassingFileName = "run-known-passing.txt",
    // (the three that wait for an interrupt run to the interpreter's limit, which both of the JVM's
    // compilers reach in a quarter of the time the first alone takes)
    java = listOf("java", "-XX:+UseSerialGC"),
)

// Post-optimizer MIR text. Compares `dampf.tools.Mir -O` (via MirOptText) against
// `dampfr-mir mir-opt`. Gated on compiler/dampfr/mir/opt-known-passing.txt, which grows one follow-up slice
// at a time as passes are ported. dampfr's side of the pipeline is a scaffold today: it calls
// only the already-ported passes (Simplify, Licm, StrengthReduce, Gvn, DeadCode, SplitWords,
// SinkCompares, Schedule) in Java's call order, with the missing passes marked in place in
// compiler/dampfr/mir/src/optimizer.rs.
val dampfrMirOptDiff = registerDampfrMirDiff(
    taskName = "dampfrMirOptDiff",
    dampfrSubcommand = "mir-opt",
    javaDriver = "MirOptText",
    outputDirName = "dampfrMirOptDiff",
    descriptionText = "Diffs dampfr-mir's post-optimizer MIR text against dampf's on every exec test",
    knownPassingFileName = "opt-known-passing.txt",
)

// Ranges + CountedLoops + Hints analyses. These analyses are read-only (except for
// Hints.strip, which folds hint branches); the diff compares the dumped analysis result.
// Gated on compiler/dampfr/mir/analysis-known-passing.txt; grows as follow-up slices wire the analyses
// into narrowing passes.
val dampfrMirAnalysisDiff = registerDampfrMirDiff(
    taskName = "dampfrMirAnalysisDiff",
    dampfrSubcommand = "ranges",
    javaDriver = "RangesDump",
    outputDirName = "dampfrMirAnalysisDiff",
    descriptionText = "Diffs dampfr-mir's Ranges + CountedLoops + Hints dump against dampf's on every exec test",
    knownPassingFileName = "analysis-known-passing.txt",
)

// Both launchers find the installation's folder, the jars in java/ (lib/ is the kit's library in a
// release, ADR-6F60Z9QJ), and the release's own Java in jre/ before any Java of the machine.
subprojects {
    tasks.withType<CreateStartScripts>().configureEach {
        doLast {
            fun String.swap(old: String, new: String): String {
                check(old in this) { "the start script no longer has: $old" }
                return replace(old, new)
            }
            unixScript.writeText(unixScript.readText()
                .swap("__APP_HOME__", "'\"\$APP_HOME\"'")
                .swap("\$APP_HOME/lib/", "\$APP_HOME/java/")
                .swap("if [ -n \"\$JAVA_HOME\" ] ; then",
                    "if [ -x \"\$APP_HOME/jre/bin/java\" ] ; then\n" +
                        "    JAVACMD=\$APP_HOME/jre/bin/java\n" +
                        "elif [ -n \"\$JAVA_HOME\" ] ; then"))
            windowsScript.writeText(windowsScript.readText()
                .swap("__APP_HOME__", "%APP_HOME%")
                .swap("%APP_HOME%\\lib\\", "%APP_HOME%\\java\\")
                .swap("if defined JAVA_HOME goto findJavaFromJavaHome",
                    "set JAVA_EXE=%APP_HOME%\\jre\\bin\\java.exe\r\n" +
                        "if exist \"%JAVA_EXE%\" goto execute\r\n\r\n" +
                        "if defined JAVA_HOME goto findJavaFromJavaHome"))
        }
    }
    plugins.withId("java") {
        tasks.named("check") {
            dependsOn(dampfrMirTextDiff)
            dependsOn(dampfrMirRunDiff)
            dependsOn(dampfrMirOptDiff)
            dependsOn(dampfrMirAnalysisDiff)
        }
    }
}

// The frontend's diff harness: compiles dampfr's frontend (compiler/dampfr/frontend/), compiles the
// standalone Java AST-dump helper (compiler/dampfr/frontend/java-side/AstDump.java — not part of dampf.Main), and for
// every .c in compiler/dampf/src/test/resources/exec/ compares the two dumps byte-for-byte. A test
// listed in compiler/dampfr/frontend/known-passing.txt must match or the task fails; a test not in that list is
// reported but does not fail. Lets coverage grow without breaking CI.
tasks.register("dampfrFrontendDiff") {
    group = "verification"
    description = "Diffs dampfr-frontend' typed AST against Java dampf's on every exec test"
    val execDir = rootProject.file("compiler/dampf/src/test/resources/exec")
    val kitInclude = rootProject.file("lib/include").absolutePath
    val dampfrFrontendDir = dampfrWorkspace.dir("frontend").asFile
    val knownPassingFile = dampfrFrontendDir.resolve("known-passing.txt")
    val classpathRoots = listOf(
        rootProject.file("compiler/dampf/build/classes/java/main"),
        rootProject.file("compiler/dampf/build/resources/main"),
    )
    inputs.dir(dampfrFrontendDir.resolve("src"))
    inputs.file(dampfrFrontendDir.resolve("Cargo.toml"))
    inputs.file(dampfrWorkspace.file("Cargo.toml"))
    inputs.file(dampfrFrontendDir.resolve("java-side/AstDump.java"))
    inputs.file(knownPassingFile)
    inputs.files(execDir.listFiles { f -> f.name.endsWith(".c") })
    outputs.dir(layout.buildDirectory.dir("dampfrFrontendDiff"))
    dependsOn(":dampf:compileJava", ":dampf:processResources")
    onlyIf { cargoAvailable() }
    doLast {
        // 1. cargo build --release
        dampfrWorkspace.asFile.resolve("target/release").mkdirs()
        val cargoStatus = ProcessBuilder("cargo", "build", "--release")
            .directory(dampfrFrontendDir).inheritIO().start().waitFor()
        if (cargoStatus != 0) {
            throw GradleException("cargo build --release failed (exit $cargoStatus)")
        }
        val dampfrBin = dampfrWorkspace.asFile.resolve("target/release/dampfr-frontend")
        if (!dampfrBin.canExecute()) {
            throw GradleException("dampfr binary not found at $dampfrBin")
        }

        // 2. Find antlr4-runtime jar from the Gradle cache (same place run.sh uses).
        val gradleCaches = file(System.getProperty("user.home")).resolve(".gradle/caches")
        val antlr = fileTree(gradleCaches) { include("**/antlr4-runtime-*.jar") }.files.firstOrNull()
            ?: throw GradleException("antlr4-runtime jar not in ~/.gradle/caches")
        val cp = (classpathRoots + antlr).joinToString(File.pathSeparator) { it.absolutePath }

        // 3. Compile the Java helper once.
        val javaSideDir = dampfrFrontendDir.resolve("java-side")
        val javaSideClass = javaSideDir.resolve("AstDump.class")
        val javaSideSrc = javaSideDir.resolve("AstDump.java")
        if (!javaSideClass.exists() || javaSideClass.lastModified() < javaSideSrc.lastModified()) {
            val javacStatus = ProcessBuilder("javac", "-cp", cp, "-d", javaSideDir.absolutePath, javaSideSrc.absolutePath)
                .inheritIO().start().waitFor()
            if (javacStatus != 0) {
                throw GradleException("javac on AstDump.java failed (exit $javacStatus)")
            }
        }

        // 4. Per-test diff.
        val known = knownPassingFile.readLines().map { it.trim() }.filter { it.isNotBlank() && !it.startsWith("#") }.toSet()
        val tests = execDir.listFiles { f -> f.name.endsWith(".c") }!!.sortedBy { it.name }
        val outDir = layout.buildDirectory.dir("dampfrFrontendDiff").get().asFile
        outDir.mkdirs()

        val passed = mutableListOf<String>()
        val failedKnown = mutableListOf<Pair<String, String>>()
        val failedOther = mutableListOf<Pair<String, String>>()
        val newlyPassing = mutableListOf<String>()

        val runs = inParallel(tests) { c ->
            val name = c.nameWithoutExtension
            runInto(outDir.resolve("$name.dampfr.txt"), listOf(dampfrBin.absolutePath, "ast-dump", "-I", kitInclude, c.absolutePath)) to
                runInto(outDir.resolve("$name.java.txt"), javaForOneProgram +
                    listOf("-cp", "${javaSideDir.absolutePath}${File.pathSeparator}$cp", "AstDump", c.absolutePath, kitInclude))
        }
        for ((c, ran) in tests.zip(runs)) {
            val name = c.nameWithoutExtension
            val dampfrOut = outDir.resolve("$name.dampfr.txt")
            val javaOut = outDir.resolve("$name.java.txt")
            val (rc, rerr) = ran.first
            val (jrc, jerr) = ran.second
            if (rc != 0) {
                val msg = "dampfr-frontend exit $rc: ${rerr.lines().firstOrNull()?.take(200) ?: ""}"
                if (name in known) failedKnown += name to msg else failedOther += name to msg
                continue
            }

            if (jrc != 0) {
                val msg = "java AstDump exit $jrc: ${jerr.lines().firstOrNull()?.take(200) ?: ""}"
                if (name in known) failedKnown += name to msg else failedOther += name to msg
                continue
            }

            val dampfrBytes = dampfrOut.readBytes()
            val javaBytes = javaOut.readBytes()
            if (dampfrBytes.contentEquals(javaBytes)) {
                passed += name
                if (name !in known) newlyPassing += name
            } else {
                val diffErr = ByteArrayOutputStream()
                val d = ProcessBuilder("diff", "-u", javaOut.absolutePath, dampfrOut.absolutePath)
                    .redirectOutput(outDir.resolve("$name.diff.txt")).redirectErrorStream(true).start()
                d.errorStream.copyTo(diffErr); d.waitFor()
                val msg = "ast-dump mismatch (see build/dampfrFrontendDiff/$name.diff.txt)"
                if (name in known) failedKnown += name to msg else failedOther += name to msg
            }
        }

        // 5. Report.
        println()
        println("dampfrFrontendDiff: ${passed.size} of ${tests.size} tests match byte-for-byte.")
        println("  known-passing (must stay green): ${passed.count { it in known }} of ${known.size}")
        if (newlyPassing.isNotEmpty()) {
            println("  newly passing (add to known-passing.txt): ${newlyPassing.size}")
            newlyPassing.sorted().forEach { println("    + $it") }
        }
        if (failedOther.isNotEmpty()) {
            println("  not yet passing (${failedOther.size}):")
            failedOther.sortedBy { it.first }.forEach { (n, m) -> println("    - $n  $m") }
        }
        if (failedKnown.isNotEmpty()) {
            println()
            println("REGRESSED known-passing tests (${failedKnown.size}):")
            failedKnown.sortedBy { it.first }.forEach { (n, m) -> println("    * $n  $m") }
            throw GradleException("dampfrFrontendDiff: ${failedKnown.size} regression(s) in known-passing tests")
        }
        val missing = known - passed.toSet()
        if (missing.isNotEmpty()) {
            throw GradleException("dampfrFrontendDiff: known-passing tests not found or skipped: ${missing.sorted()}")
        }
    }
}

// Wire the diff harness into `check` (and therefore `build`) so a regression in the Rust port
// fails CI, while tests not yet in known-passing.txt only inform.
subprojects {
    plugins.withId("java") {
        tasks.named("check") { dependsOn(rootProject.tasks.named("dampfrFrontendDiff")) }
    }
}

// dampfrPreprocessDiff: dampf's preprocessor in Rust (compiler/dampfr/frontend/src/pp) against Java's. The text with its
// line markers must be the same byte for byte, and an error the same message at the same place, for
// the cases of compiler/dampfr/frontend/fixtures/preprocess/cases.txt (PreprocessTest's and every error there is), the
// files of OracleTest, every file of the 12 examples' SNES builds with the folders and defines of the
// kit's build, and the programs of RandomMacros for the seeds 1 to 300 (-PppSeeds=N: 1 to N).
// compiler/dampfr/codegen/java-side/PreprocessDump.java makes Java's side and the list of the cases.
val dampfrPreprocessDiff = tasks.register("dampfrPreprocessDiff") {
    group = "verification"
    description = "Diffs dampfr-frontend' preprocessed text and errors against dampf's"
    val dampfrFrontendDir = dampfrWorkspace.dir("frontend").asFile
    val javaSide = listOf(rootProject.file("compiler/dampfr/codegen/java-side/PreprocessDump.java"),
        rootProject.file("compiler/dampf/src/test/java/dampf/frontend/pp/RandomMacros.java"))
    val headers = rootProject.file("compiler/dampf/src/main/resources/dampf/include")
    val classpathRoots = listOf("compiler/dampf", "cli").flatMap { listOf("$it/build/classes/java/main", "$it/build/resources/main") }
        .map { rootProject.file(it) }
    val seeds = (findProperty("ppSeeds") ?: "300").toString()
    inputs.property("seeds", seeds)
    inputs.files(fileTree(dampfrFrontendDir) { include("src/**", "Cargo.toml", "fixtures/**") }, dampfrWorkspace.file("Cargo.toml"))
    inputs.files(javaSide)
    inputs.files(classpathRoots)
    inputs.files(fileTree("compiler/dampf/src/test/resources") { include("exec/**", "spelling/**", "style/**") })
    inputs.files(fileTree("lib") { include("include/**", "snes/**") })
    inputs.files(fileTree("examples") { exclude("*/build/**") })
    outputs.dir(layout.buildDirectory.dir("dampfrPreprocessDiff"))
    dependsOn(":dampf:classes", ":cli:classes")
    onlyIf { cargoAvailable() }
    doLast {
        fun run(what: String, vararg command: String, directory: File = rootProject.projectDir) {
            val process = ProcessBuilder(*command).directory(directory).redirectErrorStream(true).start()
            process.inputStream.bufferedReader().forEachLine { println(it) }
            val exit = process.waitFor()
            if (exit != 0) {
                throw GradleException("dampfrPreprocessDiff: $what (exit $exit)")
            }
        }
        run("cargo build --release failed", "cargo", "build", "--release", directory = dampfrFrontendDir)
        val antlr = fileTree(file(System.getProperty("user.home")).resolve(".gradle/caches")) { include("**/antlr4-runtime-*.jar") }
            .files.firstOrNull() ?: throw GradleException("antlr4-runtime jar not in ~/.gradle/caches")
        val cp = (classpathRoots + antlr).joinToString(File.pathSeparator) { it.absolutePath }
        val outDir = layout.buildDirectory.dir("dampfrPreprocessDiff").get().asFile
        outDir.deleteRecursively()
        val classes = outDir.resolve("classes")
        val results = outDir.resolve("results")
        results.mkdirs()
        run("javac on java-side failed", "javac", "-cp", cp, "-d", classes.path, *javaSide.map { it.path }.toTypedArray())
        run("PreprocessDump failed", "java", "-Ddampf.include=$headers", "-cp", "$classes${File.pathSeparator}$cp",
            "dampf.frontend.pp.PreprocessDump", results.path,
            dampfrFrontendDir.resolve("fixtures/preprocess/cases.txt").path, dampfrFrontendDir.resolve("fixtures/preprocess/files").path, seeds)

        val dampfrBin = dampfrWorkspace.asFile.resolve("target/release/dampfr-frontend").path
        val differ = mutableListOf<String>()
        val crashes = mutableListOf<String>()
        var same = 0
        var errors = 0
        val cases = results.resolve("index.txt").readLines()
        for (case in cases) {
            val fields = case.split('\t')
            val (n, name) = fields
            val text = results.resolve("$n.dampfr.txt")
            val error = results.resolve("$n.dampfr.err.txt")
            val dampfrExit = ProcessBuilder(listOf(dampfrBin, "preprocess", "--headers-dir", headers.path) + fields.drop(2))
                .directory(rootProject.projectDir).redirectOutput(text).redirectError(error).start().waitFor()
            val javaExit = results.resolve("$n.exit").readText().toInt()
            val javaText = results.resolve("$n.java.txt")
            if (javaExit == 3) {
                // dampf's preprocessor crashes; dampfr's must refuse the program
                crashes += "$name: dampf: ${javaText.readText().trim()}; dampfr: ${error.readText().trim()}"
                if (dampfrExit != 1) differ += "$name: dampf crashes, dampfr exit $dampfrExit"
                continue
            }
            val dampfrText = if (dampfrExit == 0) text else error
            if (dampfrExit != javaExit || !dampfrText.readBytes().contentEquals(javaText.readBytes())) {
                val java = javaText.readLines()
                val dampfr = dampfrText.readLines()
                val line = (0..maxOf(java.size, dampfr.size)).first { java.getOrNull(it) != dampfr.getOrNull(it) || it >= java.size }
                differ += "$name ($n.java.txt, ${dampfrText.name}), line ${line + 1}:\n" +
                    "        dampf: ${java.getOrNull(line)}\n        dampfr:  ${dampfr.getOrNull(line)}"
            } else {
                same++
                if (javaExit == 1) errors++
            }
        }
        println()
        println("dampfrPreprocessDiff: ${cases.size} cases, $same the same byte for byte ($errors of them an error), ${crashes.size} where dampf's preprocessor crashes.")
        if (crashes.isNotEmpty()) {
            println("  dampf's preprocessor crashes, dampfr's must report an error:")
            crashes.forEach { println("    - $it") }
        }
        if (differ.isNotEmpty()) {
            println("  DIFFER (files in build/dampfrPreprocessDiff/results):")
            differ.take(20).forEach { println("    * $it") }
            throw GradleException("dampfrPreprocessDiff: ${differ.size} case(s) differ")
        }
    }
}

subprojects {
    plugins.withId("java") {
        tasks.named("check") { dependsOn(dampfrPreprocessDiff) }
    }
}

// compiler/dampfr/codegen/: the Rust port of dampf's LIR, 65816 codegen and SNES ROM builder (Track D).
// See compiler/dampfr/codegen/README.md for its diff tasks and compiler/dampfr/codegen/JOURNAL.md for the state of the port.
val dampfrCodegenDir = dampfrWorkspace.dir("codegen")
val dampfrCodegenSamplesDir = dampfrCodegenDir.dir("samples").asFile
val dampfrCodegenKnownPassing = dampfrCodegenDir.file("known-passing.txt").asFile

val dampfrLirTextDiff = tasks.register("dampfrLirTextDiff") {
    group = "verification"
    description = "Diffs dampfr's LIR parse+print round-trip against dampf.lir.LParser/LPrinter on every hand-crafted sample"
    val classpathRoots = listOf(
        rootProject.file("compiler/dampf/build/classes/java/main"),
        rootProject.file("compiler/dampf/build/resources/main"),
    )
    inputs.dir(dampfrCodegenDir.dir("src"))
    inputs.file(dampfrCodegenDir.file("Cargo.toml"))
    inputs.file(dampfrWorkspace.file("Cargo.toml"))
    inputs.file(dampfrCodegenDir.file("java-side/LirRoundtrip.java"))
    inputs.file(dampfrCodegenKnownPassing)
    inputs.files(dampfrCodegenSamplesDir.listFiles { f -> f.name.endsWith(".s") } ?: emptyArray<File>())
    outputs.dir(layout.buildDirectory.dir("dampfrLirTextDiff"))
    dependsOn(":dampf:compileJava", ":dampf:processResources")
    onlyIf { cargoAvailable() }
    doLast {
        val dampfrCodegenDirFile = dampfrCodegenDir.asFile
        val cargoStatus = ProcessBuilder("cargo", "build", "--release")
            .directory(dampfrCodegenDirFile).inheritIO().start().waitFor()
        if (cargoStatus != 0) {
            throw GradleException("cargo build --release failed (exit $cargoStatus)")
        }
        val dampfrBin = dampfrWorkspace.asFile.resolve("target/release/dampfr-dump")
        if (!dampfrBin.canExecute()) {
            throw GradleException("dampfr binary not found at $dampfrBin")
        }

        val gradleCaches = file(System.getProperty("user.home")).resolve(".gradle/caches")
        val antlr = fileTree(gradleCaches) { include("**/antlr4-runtime-*.jar") }.files.firstOrNull()
            ?: throw GradleException("antlr4-runtime jar not in ~/.gradle/caches")
        val cp = (classpathRoots + antlr).joinToString(File.pathSeparator) { it.absolutePath }

        val javaSideDir = dampfrCodegenDirFile.resolve("java-side")
        val javaSideClass = javaSideDir.resolve("LirRoundtrip.class")
        val javaSideSrc = javaSideDir.resolve("LirRoundtrip.java")
        if (!javaSideClass.exists() || javaSideClass.lastModified() < javaSideSrc.lastModified()) {
            val javacStatus = ProcessBuilder("javac", "-cp", cp, "-d", javaSideDir.absolutePath, javaSideSrc.absolutePath)
                .inheritIO().start().waitFor()
            if (javacStatus != 0) {
                throw GradleException("javac on LirRoundtrip.java failed (exit $javacStatus)")
            }
        }

        val allKnown = dampfrCodegenKnownPassing.readLines().map { it.trim() }.filter { it.isNotBlank() && !it.startsWith("#") }.toSet()
        val samples = (dampfrCodegenSamplesDir.listFiles { f -> f.name.endsWith(".s") } ?: emptyArray()).sortedBy { it.name }
        // Disjoint namespace: dampfrLirTextDiff only gates on known-passing entries whose names
        // correspond to a `.s` sample in `samples/`. The rest are for dampfrRomDiff (.c tests).
        val sampleNames = samples.map { it.nameWithoutExtension }.toSet()
        val known = allKnown.filter { it in sampleNames }.toSet()
        val outDir = layout.buildDirectory.dir("dampfrLirTextDiff").get().asFile
        outDir.mkdirs()

        val passed = mutableListOf<String>()
        val failedKnown = mutableListOf<Pair<String, String>>()
        val failedOther = mutableListOf<Pair<String, String>>()
        val newlyPassing = mutableListOf<String>()

        for (s in samples) {
            val name = s.nameWithoutExtension
            val dampfrOut = outDir.resolve("$name.dampfr.txt")
            val javaOut = outDir.resolve("$name.java.txt")

            fun run(cmd: List<String>, out: java.io.File): Pair<Int, String> {
                val err = ByteArrayOutputStream()
                val p = ProcessBuilder(cmd).redirectErrorStream(false).redirectOutput(out).start()
                p.errorStream.copyTo(err)
                return p.waitFor() to err.toString(Charsets.UTF_8)
            }

            val (rc, rerr) = run(listOf(dampfrBin.absolutePath, "lir-text", s.absolutePath), dampfrOut)
            val (jc, jerr) = run(
                listOf("java", "-cp", "${javaSideDir.absolutePath}${File.pathSeparator}$cp", "LirRoundtrip", s.absolutePath),
                javaOut,
            )
            when {
                rc != 0 -> {
                    val msg = "dampfr exit $rc: ${rerr.lines().firstOrNull()?.take(200) ?: ""}"
                    if (name in known) failedKnown += name to msg else failedOther += name to msg
                }
                jc != 0 -> {
                    val msg = "LirRoundtrip exit $jc: ${jerr.lines().firstOrNull()?.take(200) ?: ""}"
                    if (name in known) failedKnown += name to msg else failedOther += name to msg
                }
                else -> {
                    if (dampfrOut.readBytes().contentEquals(javaOut.readBytes())) {
                        passed += name
                        if (name !in known) newlyPassing += name
                    } else {
                        val diff = ProcessBuilder("diff", "-u", javaOut.absolutePath, dampfrOut.absolutePath)
                            .redirectOutput(outDir.resolve("$name.diff.txt")).redirectErrorStream(true).start()
                        diff.waitFor()
                        val msg = "mismatch (see build/dampfrLirTextDiff/$name.diff.txt)"
                        if (name in known) failedKnown += name to msg else failedOther += name to msg
                    }
                }
            }
        }

        println()
        println("dampfrLirTextDiff: ${passed.size} of ${samples.size} samples match byte-for-byte.")
        println("  known-passing (must stay green): ${passed.count { it in known }} of ${known.size}")
        if (newlyPassing.isNotEmpty()) {
            println("  newly passing (add to known-passing.txt): ${newlyPassing.size}")
            newlyPassing.sorted().forEach { println("    + $it") }
        }
        if (failedOther.isNotEmpty()) {
            println("  not yet passing (${failedOther.size}):")
            failedOther.sortedBy { it.first }.forEach { (n, m) -> println("    - $n  $m") }
        }
        if (failedKnown.isNotEmpty()) {
            println()
            println("REGRESSED known-passing samples (${failedKnown.size}):")
            failedKnown.sortedBy { it.first }.forEach { (n, m) -> println("    * $n  $m") }
            throw GradleException("dampfrLirTextDiff: ${failedKnown.size} regression(s) in known-passing samples")
        }
        val missing = known - passed.toSet()
        if (missing.isNotEmpty()) {
            throw GradleException("dampfrLirTextDiff: known-passing samples not found or passed: ${missing.sorted()}")
        }
    }
}

// dampfrRomDiff: build each test with both pipelines and diff the .sfc. Scans the exec corpus
// (compiler/dampf/src/test/resources/exec, shared with the Java tests), compiler/dampfr/codegen/fixtures (tiny.c)
// and compiler/dampfr/codegen/fixtures/rom (what globals and their data can look like; for this task only) and
// fixtures/interrupts (programs with interrupt handlers; also for dampfrLirRunDiff).
//
// Where the ROMs differ, the task says on which side. It is the code when the two programs'
// assembly is the same but for the bodies of the functions, and dampfr makes dampf's own ROM
// out of dampf's assembly: then the data, the layout, the header and the runtime are right, and the
// difference is one dampfrLirDiff has as well. Anything else is a fault of the ROM side and fails the
// task, listed or not. A test in known-passing.txt must be identical.
val dampfrCodegenFixturesDir = dampfrCodegenDir.dir("fixtures").asFile
val dampfrRomDiff = tasks.register("dampfrRomDiff") {
    group = "verification"
    description = "Diffs dampfr's .sfc and .timing.txt against dampf's for every C fixture and exec test"
    inputs.dir(dampfrCodegenDir.dir("src"))
    inputs.file(dampfrCodegenDir.file("Cargo.toml"))
    inputs.file(dampfrWorkspace.file("Cargo.toml"))
    inputs.file(dampfrCodegenKnownPassing)
    inputs.files(execDir.listFiles { f -> f.name.endsWith(".c") })
    inputs.files(fileTree(execDir) { include("asm/*.s") })   // (DAMPF_ASM)
    if (dampfrCodegenFixturesDir.exists()) {
        inputs.files(fileTree(dampfrCodegenFixturesDir) { include("*.c", "rom/*.c", "rom/asm/*.s", "interrupts/*.c") })
    }
    outputs.dir(layout.buildDirectory.dir("dampfrRomDiff"))
    dependsOn(":dampf:compileJava", ":dampf:processResources")
    onlyIf { cargoAvailable() }
    doLast {
        val dampfrCodegenDirFile = dampfrCodegenDir.asFile
        val cargoStatus = ProcessBuilder("cargo", "build", "--release")
            .directory(dampfrCodegenDirFile).inheritIO().start().waitFor()
        if (cargoStatus != 0) {
            throw GradleException("cargo build --release failed (exit $cargoStatus)")
        }
        val dampfrBin = dampfrWorkspace.asFile.resolve("target/release/dampfr")
        if (!dampfrBin.canExecute()) {
            throw GradleException("dampfr binary not found at $dampfrBin")
        }

        // Classpath to call dampf.Main build in-process (same shape as dampfrLirTextDiff).
        val classpathRoots = listOf(
            rootProject.file("compiler/dampf/build/classes/java/main"),
            rootProject.file("compiler/dampf/build/resources/main"),
        )
        val gradleCaches = file(System.getProperty("user.home")).resolve(".gradle/caches")
        val antlr = fileTree(gradleCaches) { include("**/antlr4-runtime-*.jar") }.files.firstOrNull()
            ?: throw GradleException("antlr4-runtime jar not in ~/.gradle/caches")
        val cp = (classpathRoots + antlr).joinToString(File.pathSeparator) { it.absolutePath }

        val allKnown = dampfrCodegenKnownPassing.readLines().map { it.trim() }.filter { it.isNotBlank() && !it.startsWith("#") }.toSet()
        val execTests: List<File> = (execDir.listFiles { f -> f.name.endsWith(".c") } ?: emptyArray()).toList()
        val fixtureTests: List<File> = if (dampfrCodegenFixturesDir.exists()) {
            fileTree(dampfrCodegenFixturesDir) { include("*.c", "rom/*.c", "interrupts/*.c") }.files.toList()
        } else {
            emptyList()
        }
        // All C-file test names (exec + fixtures) that the task gates on. Names in known-passing.txt
        // that match sample names from dampfrLirTextDiff are filtered out here (disjoint namespace).
        val testFiles: List<File> = (execTests + fixtureTests).sortedBy { it.name }
        val testNames = testFiles.map { it.nameWithoutExtension }.toSet()
        val known = allKnown.filter { it in testNames }.toSet()
        val outDir = layout.buildDirectory.dir("dampfrRomDiff").get().asFile
        outDir.mkdirs()

        // the assembly of a program's modules: <name>.s, or <name>_1.s, <name>_2.s, ...
        fun assemblyModules(dir: File, name: String): List<File> =
            dir.resolve("$name.s").let { one ->
                if (one.exists()) listOf(one)
                else generateSequence(1) { it + 1 }.map { dir.resolve("${name}_$it.s") }.takeWhile { it.exists() }.toList()
            }

        // what is wrong with the ROM dampfr's assembler, linker and ROM builder make of dampf's
        // assembly in dir, null if it is dampf's
        fun linkFault(dir: File, name: String): String? {
            val linked = dir.resolve("$name.linked.sfc")
            val err = ByteArrayOutputStream()
            val p = ProcessBuilder(listOf(dampfrBin.absolutePath, "link") + assemblyModules(dir, name).map { it.absolutePath }
                    + listOf("-o", linked.absolutePath)).redirectErrorStream(false).start()
            p.errorStream.copyTo(err)
            return when {
                p.waitFor() != 0 -> "link of dampf's assembly: ${err.toString(Charsets.UTF_8).lines().firstOrNull()?.take(200) ?: ""}"
                !linked.readBytes().contentEquals(dir.resolve("$name.sfc").readBytes()) -> "link of dampf's assembly gives another ROM"
                else -> null
            }
        }

        // its lines without comments, debug information and what is between .proc and .endproc
        fun withoutCode(module: File): List<String> {
            var inProc = false
            return module.readLines().mapNotNull { raw ->
                val end = raw.indices.firstOrNull { raw[it] == ';' && raw.substring(0, it).count { c -> c == '"' } % 2 == 0 }
                val line = raw.substring(0, end ?: raw.length).trim().replace(Regex("\\s+"), " ")
                if (line == ".endproc") inProc = false
                val keep = !inProc && line.isNotEmpty() && !line.startsWith(".dbg ")
                if (line.startsWith(".proc ")) inProc = true
                line.takeIf { keep }
            }
        }

        val passed = mutableListOf<String>()
        val skipped = mutableListOf<Pair<String, String>>()
        val codeDiffers = mutableListOf<String>()
        val romSideDiffers = mutableListOf<Pair<String, String>>()
        val timingDiffers = mutableListOf<String>()
        val failedKnown = mutableListOf<Pair<String, String>>()
        val failedOther = mutableListOf<Pair<String, String>>()
        val newlyPassing = mutableListOf<String>()

        val kitInclude = rootProject.file("lib/include").absolutePath
        val runs = inParallel(testFiles) { c ->
            val name = c.nameWithoutExtension
            // a folder each, fresh: both write the assembly of every module next to the ROM
            val (dampfrDir, javaDir) = listOf("dampfr", "java").map { outDir.resolve("$it-$name") }.onEach {
                it.deleteRecursively()
                it.mkdirs()
            }
            runInto(dampfrDir.resolve("output.txt"), listOf(dampfrBin.absolutePath, "compile", "-I", kitInclude, c.absolutePath,
                "-o", dampfrDir.resolve("$name.sfc").absolutePath, "--entry", "test_main")) to
                runInto(javaDir.resolve("output.txt"), javaForOneProgram + listOf("-cp", cp, "dampf.Main", "build",
                    "-o", javaDir.resolve("$name.sfc").absolutePath, "--entry", "test_main", "-I", kitInclude, c.absolutePath))
        }
        for ((c, ran) in testFiles.zip(runs)) {
            val name = c.nameWithoutExtension
            val dampfrDir = outDir.resolve("dampfr-$name")
            val javaDir = outDir.resolve("java-$name")
            val dampfrOut = dampfrDir.resolve("$name.sfc")
            val javaOut = javaDir.resolve("$name.sfc")
            val (rc, rerr) = ran.first
            val (jc, jerr) = ran.second
            if (rc == 2) {
                skipped += name to (rerr.lines().firstOrNull()?.take(200) ?: "")
                if (name in known) {
                    failedKnown += name to "dampfr skipped (${rerr.lines().firstOrNull()?.take(200) ?: ""})"
                }
            } else if (rc != 0) {
                val msg = "dampfr exit $rc: ${rerr.lines().firstOrNull()?.take(200) ?: ""}"
                if (name in known) failedKnown += name to msg else failedOther += name to msg
                continue
            }

            if (jc != 0) {
                val msg = "dampf build exit $jc: ${jerr.lines().firstOrNull()?.take(200) ?: ""}"
                if (name in known) failedKnown += name to msg else failedOther += name to msg
                continue
            }

            // dampf's assembly through dampfr's assembler, linker and ROM builder, also for a
            // program dampfr cannot compile yet
            linkFault(javaDir, name)?.let { romSideDiffers += name to it }
            if (rc == 2) {
                continue
            }

            // Compare bytes.
            val rbytes = dampfrOut.readBytes()
            val jbytes = javaOut.readBytes()
            if (rbytes.contentEquals(jbytes) && !dampfrDir.resolve("$name.timing.txt").readBytes()
                    .contentEquals(javaDir.resolve("$name.timing.txt").readBytes())) {
                timingDiffers += name
            } else if (rbytes.contentEquals(jbytes)) {
                passed += name
                if (name !in known) newlyPassing += name
            } else {
                // the rest of the assembly: the code is all that may differ
                val java = assemblyModules(javaDir, name).flatMap { withoutCode(it) }
                val dampfr = assemblyModules(dampfrDir, name).flatMap { withoutCode(it) }
                val line = (0 until maxOf(java.size, dampfr.size)).firstOrNull { java.getOrNull(it) != dampfr.getOrNull(it) }
                if (line != null) {
                    romSideDiffers += name to "besides code: dampf '${java.getOrNull(line)}', dampfr '${dampfr.getOrNull(line)}'"
                } else {
                    codeDiffers += name
                }
                if (name in known) failedKnown += name to "the ROMs differ"
            }
        }

        println()
        println("dampfrRomDiff: ${testFiles.size} C tests scanned, ${passed.size} byte-identical, ${skipped.size} skipped by dampfr.")
        println("  known-passing (must stay green): ${passed.count { it in known }} of ${known.size}")
        if (newlyPassing.isNotEmpty()) {
            println("  newly passing (add to known-passing.txt): ${newlyPassing.size}")
            newlyPassing.sorted().forEach { println("    + $it") }
        }
        if (codeDiffers.isNotEmpty()) {
            println("  only the code of functions differs (see dampfrLirDiff): ${codeDiffers.size}")
            codeDiffers.sorted().chunked(6).forEach { println("    - ${it.joinToString(", ")}") }
        }
        if (skipped.isNotEmpty()) {
            println("  skipped (${skipped.size}):")
            skipped.sortedBy { it.first }.forEach { (n, m) -> println("    - $n  ${m.removePrefix("skip: ")}") }
        }
        println("  data, layout, header or link differ: ${romSideDiffers.size}")
        romSideDiffers.sortedBy { it.first }.forEach { (n, m) -> println("    * $n  $m") }
        println("  the same ROM, another timing report (.timing.txt): ${timingDiffers.size}")
        timingDiffers.sorted().forEach { println("    * $it") }
        if (failedOther.isNotEmpty()) {
            println("  not compiled by one side (${failedOther.size}):")
            failedOther.sortedBy { it.first }.forEach { (n, m) -> println("    * $n  $m") }
        }
        if (failedKnown.isNotEmpty()) {
            println()
            println("REGRESSED known-passing tests (${failedKnown.size}):")
            failedKnown.sortedBy { it.first }.forEach { (n, m) -> println("    * $n  $m") }
            throw GradleException("dampfrRomDiff: ${failedKnown.size} regression(s) in known-passing tests")
        }
        if (timingDiffers.isNotEmpty()) {
            throw GradleException("dampfrRomDiff: the timing report of ${timingDiffers.sorted()} is not dampf's")
        }
        val missing = known - passed.toSet()
        if (missing.isNotEmpty()) {
            throw GradleException("dampfrRomDiff: known-passing tests not found or passed: ${missing.sorted()}")
        }
        val broken = (romSideDiffers + failedOther).map { it.first }.sorted()
        if (broken.isNotEmpty()) {
            throw GradleException("dampfrRomDiff: wrong besides the functions' code, or not compiled: $broken")
        }
    }
}

// dampfrWeightsDiff: for every .c in the exec corpus, dump the block weights from both sides
// (dampf.backend.Weights.of via the WeightsDump driver, and dampfr-dump weights <file.c>) and
// diff them byte-for-byte. Gated by compiler/dampfr/codegen/weights-known-passing.txt (separate from
// dampfrLirTextDiff / dampfrRomDiff gates to keep disjoint namespaces). A listed test that
// mismatches fails the build; a newly-matching test is reported informationally.
val dampfrCodegenWeightsKnownPassing = dampfrCodegenDir.file("weights-known-passing.txt").asFile
val dampfrWeightsDiff = tasks.register("dampfrWeightsDiff") {
    group = "verification"
    description = "Diffs dampfr's Weights dump against dampf.backend.Weights on every exec test"
    inputs.dir(dampfrCodegenDir.dir("src"))
    inputs.file(dampfrCodegenDir.file("Cargo.toml"))
    inputs.file(dampfrWorkspace.file("Cargo.toml"))
    inputs.file(dampfrCodegenDir.file("java-side/WeightsDump.java"))
    inputs.file(dampfrCodegenWeightsKnownPassing)
    inputs.files(execDir.listFiles { f -> f.name.endsWith(".c") })
    outputs.dir(layout.buildDirectory.dir("dampfrWeightsDiff"))
    dependsOn(":dampf:compileJava", ":dampf:processResources")
    onlyIf { cargoAvailable() }
    doLast {
        val dampfrCodegenDirFile = dampfrCodegenDir.asFile
        val cargoStatus = ProcessBuilder("cargo", "build", "--release")
            .directory(dampfrCodegenDirFile).inheritIO().start().waitFor()
        if (cargoStatus != 0) {
            throw GradleException("cargo build --release failed (exit $cargoStatus)")
        }
        val dampfrBin = dampfrWorkspace.asFile.resolve("target/release/dampfr-dump")
        if (!dampfrBin.canExecute()) {
            throw GradleException("dampfr binary not found at $dampfrBin")
        }

        val classpathRoots = listOf(
            rootProject.file("compiler/dampf/build/classes/java/main"),
            rootProject.file("compiler/dampf/build/resources/main"),
        )
        val gradleCaches = file(System.getProperty("user.home")).resolve(".gradle/caches")
        val antlr = fileTree(gradleCaches) { include("**/antlr4-runtime-*.jar") }.files.firstOrNull()
            ?: throw GradleException("antlr4-runtime jar not in ~/.gradle/caches")
        val cp = (classpathRoots + antlr).joinToString(File.pathSeparator) { it.absolutePath }

        val javaSideDir = dampfrCodegenDirFile.resolve("java-side")
        val javaSideSrc = javaSideDir.resolve("WeightsDump.java")
        val javaSideClass = javaSideDir.resolve("dampf/backend/WeightsDump.class")
        if (!javaSideClass.exists() || javaSideClass.lastModified() < javaSideSrc.lastModified()) {
            val javacStatus = ProcessBuilder("javac", "-cp", cp, "-d", javaSideDir.absolutePath, javaSideSrc.absolutePath)
                .inheritIO().start().waitFor()
            if (javacStatus != 0) {
                throw GradleException("javac on WeightsDump.java failed (exit $javacStatus)")
            }
        }
        val runCp = "${javaSideDir.absolutePath}${File.pathSeparator}$cp"

        val known = dampfrCodegenWeightsKnownPassing.readLines()
            .map { it.trim() }
            .filter { it.isNotBlank() && !it.startsWith("#") }
            .toSet()
        val execTests = (execDir.listFiles { f -> f.name.endsWith(".c") } ?: emptyArray()).toList().sortedBy { it.name }
        val outDir = layout.buildDirectory.dir("dampfrWeightsDiff").get().asFile
        outDir.mkdirs()

        val passed = mutableListOf<String>()
        val skipped = mutableListOf<String>()
        val failedKnown = mutableListOf<Pair<String, String>>()
        val failedOther = mutableListOf<Pair<String, String>>()
        val newlyPassing = mutableListOf<String>()

        val kitInclude = rootProject.file("lib/include").absolutePath
        val runs = inParallel(execTests) { c ->
            val name = c.nameWithoutExtension
            runInto(outDir.resolve("$name.dampfr.txt"), listOf(dampfrBin.absolutePath, "weights", "-I", kitInclude, c.absolutePath)) to
                runInto(outDir.resolve("$name.java.txt"), javaForOneProgram +
                    listOf("-cp", runCp, "dampf.backend.WeightsDump", c.absolutePath, kitInclude))
        }
        for ((c, ran) in execTests.zip(runs)) {
            val name = c.nameWithoutExtension
            val dampfrOut = outDir.resolve("$name.dampfr.txt")
            val javaOut = outDir.resolve("$name.java.txt")
            val (rc, rerr) = ran.first
            val (jc, jerr) = ran.second

            // Either side skipping counts as skipped; a known-passing test cannot skip.
            if (rc == 2 || jc == 2) {
                skipped += name
                if (name in known) {
                    val err = if (rc == 2) "dampfr skipped (${rerr.lines().firstOrNull()?.take(200) ?: ""})"
                        else "dampf WeightsDump skipped (${jerr.lines().firstOrNull()?.take(200) ?: ""})"
                    failedKnown += name to err
                }
                continue
            }
            if (rc != 0) {
                val msg = "dampfr exit $rc: ${rerr.lines().firstOrNull()?.take(200) ?: ""}"
                if (name in known) failedKnown += name to msg else failedOther += name to msg
                continue
            }
            if (jc != 0) {
                val msg = "dampf WeightsDump exit $jc: ${jerr.lines().firstOrNull()?.take(200) ?: ""}"
                if (name in known) failedKnown += name to msg else failedOther += name to msg
                continue
            }
            if (dampfrOut.readBytes().contentEquals(javaOut.readBytes())) {
                passed += name
                if (name !in known) newlyPassing += name
            } else {
                val diff = ProcessBuilder("diff", "-u", javaOut.absolutePath, dampfrOut.absolutePath)
                    .redirectOutput(outDir.resolve("$name.diff.txt")).redirectErrorStream(true).start()
                diff.waitFor()
                val msg = "mismatch (see build/dampfrWeightsDiff/$name.diff.txt)"
                if (name in known) failedKnown += name to msg else failedOther += name to msg
            }
        }

        println()
        println("dampfrWeightsDiff: ${execTests.size} C tests scanned, ${passed.size} byte-identical, ${skipped.size} skipped.")
        println("  known-passing (must stay green): ${passed.count { it in known }} of ${known.size}")
        if (newlyPassing.isNotEmpty()) {
            println("  newly passing (add to weights-known-passing.txt): ${newlyPassing.size}")
            newlyPassing.sorted().forEach { println("    + $it") }
        }
        if (failedOther.isNotEmpty()) {
            println("  not yet passing (${failedOther.size}):")
            failedOther.sortedBy { it.first }.take(20).forEach { (n, m) -> println("    - $n  $m") }
            if (failedOther.size > 20) println("    ... (${failedOther.size - 20} more)")
        }
        if (failedKnown.isNotEmpty()) {
            println()
            println("REGRESSED known-passing tests (${failedKnown.size}):")
            failedKnown.sortedBy { it.first }.forEach { (n, m) -> println("    * $n  $m") }
            throw GradleException("dampfrWeightsDiff: ${failedKnown.size} regression(s) in known-passing tests")
        }
        val missing = known - passed.toSet()
        if (missing.isNotEmpty()) {
            throw GradleException("dampfrWeightsDiff: known-passing tests not found or passed: ${missing.sorted()}")
        }
    }
}

// dampfrFrameLayoutDiff: for every .c in the exec corpus, dump the FrameLayout decisions from both
// sides (dampf.backend.FrameLayout via the FrameLayoutDump driver, and dampfr-dump frame-layout
// <file.c>) and diff them byte-for-byte. Gated by compiler/dampfr/codegen/frame-layout-known-passing.txt
// (separate from the other codegen gates to keep disjoint namespaces). A listed test that
// mismatches fails the build; a newly-matching test is reported informationally.
val dampfrCodegenFrameLayoutKnownPassing = dampfrCodegenDir.file("frame-layout-known-passing.txt").asFile
val dampfrFrameLayoutDiff = tasks.register("dampfrFrameLayoutDiff") {
    group = "verification"
    description = "Diffs dampfr's FrameLayout dump against dampf.backend.FrameLayout on every exec test"
    inputs.dir(dampfrCodegenDir.dir("src"))
    inputs.file(dampfrCodegenDir.file("Cargo.toml"))
    inputs.file(dampfrWorkspace.file("Cargo.toml"))
    inputs.file(dampfrCodegenDir.file("java-side/FrameLayoutDump.java"))
    inputs.file(dampfrCodegenFrameLayoutKnownPassing)
    inputs.files(execDir.listFiles { f -> f.name.endsWith(".c") })
    outputs.dir(layout.buildDirectory.dir("dampfrFrameLayoutDiff"))
    dependsOn(":dampf:compileJava", ":dampf:processResources")
    onlyIf { cargoAvailable() }
    doLast {
        val dampfrCodegenDirFile = dampfrCodegenDir.asFile
        val cargoStatus = ProcessBuilder("cargo", "build", "--release")
            .directory(dampfrCodegenDirFile).inheritIO().start().waitFor()
        if (cargoStatus != 0) {
            throw GradleException("cargo build --release failed (exit $cargoStatus)")
        }
        val dampfrBin = dampfrWorkspace.asFile.resolve("target/release/dampfr-dump")
        if (!dampfrBin.canExecute()) {
            throw GradleException("dampfr binary not found at $dampfrBin")
        }

        val classpathRoots = listOf(
            rootProject.file("compiler/dampf/build/classes/java/main"),
            rootProject.file("compiler/dampf/build/resources/main"),
        )
        val gradleCaches = file(System.getProperty("user.home")).resolve(".gradle/caches")
        val antlr = fileTree(gradleCaches) { include("**/antlr4-runtime-*.jar") }.files.firstOrNull()
            ?: throw GradleException("antlr4-runtime jar not in ~/.gradle/caches")
        val cp = (classpathRoots + antlr).joinToString(File.pathSeparator) { it.absolutePath }

        val javaSideDir = dampfrCodegenDirFile.resolve("java-side")
        val javaSideSrc = javaSideDir.resolve("FrameLayoutDump.java")
        val javaSideClass = javaSideDir.resolve("dampf/backend/FrameLayoutDump.class")
        if (!javaSideClass.exists() || javaSideClass.lastModified() < javaSideSrc.lastModified()) {
            val javacStatus = ProcessBuilder("javac", "-cp", cp, "-d", javaSideDir.absolutePath, javaSideSrc.absolutePath)
                .inheritIO().start().waitFor()
            if (javacStatus != 0) {
                throw GradleException("javac on FrameLayoutDump.java failed (exit $javacStatus)")
            }
        }
        val runCp = "${javaSideDir.absolutePath}${File.pathSeparator}$cp"

        val known = dampfrCodegenFrameLayoutKnownPassing.readLines()
            .map { it.trim() }
            .filter { it.isNotBlank() && !it.startsWith("#") }
            .toSet()
        val execTests = (execDir.listFiles { f -> f.name.endsWith(".c") } ?: emptyArray()).toList().sortedBy { it.name }
        val outDir = layout.buildDirectory.dir("dampfrFrameLayoutDiff").get().asFile
        outDir.mkdirs()

        val passed = mutableListOf<String>()
        val skipped = mutableListOf<String>()
        val failedKnown = mutableListOf<Pair<String, String>>()
        val failedOther = mutableListOf<Pair<String, String>>()
        val newlyPassing = mutableListOf<String>()

        val kitInclude = rootProject.file("lib/include").absolutePath
        val runs = inParallel(execTests) { c ->
            val name = c.nameWithoutExtension
            runInto(outDir.resolve("$name.dampfr.txt"), listOf(dampfrBin.absolutePath, "frame-layout", "-I", kitInclude, c.absolutePath)) to
                runInto(outDir.resolve("$name.java.txt"), javaForOneProgram +
                    listOf("-cp", runCp, "dampf.backend.FrameLayoutDump", c.absolutePath, kitInclude))
        }
        for ((c, ran) in execTests.zip(runs)) {
            val name = c.nameWithoutExtension
            val dampfrOut = outDir.resolve("$name.dampfr.txt")
            val javaOut = outDir.resolve("$name.java.txt")
            val (rc, rerr) = ran.first
            val (jc, jerr) = ran.second

            if (rc == 2 || jc == 2) {
                skipped += name
                if (name in known) {
                    val err = if (rc == 2) "dampfr skipped (${rerr.lines().firstOrNull()?.take(200) ?: ""})"
                        else "dampf FrameLayoutDump skipped (${jerr.lines().firstOrNull()?.take(200) ?: ""})"
                    failedKnown += name to err
                }
                continue
            }
            if (rc != 0) {
                val msg = "dampfr exit $rc: ${rerr.lines().firstOrNull()?.take(200) ?: ""}"
                if (name in known) failedKnown += name to msg else failedOther += name to msg
                continue
            }
            if (jc != 0) {
                val msg = "dampf FrameLayoutDump exit $jc: ${jerr.lines().firstOrNull()?.take(200) ?: ""}"
                if (name in known) failedKnown += name to msg else failedOther += name to msg
                continue
            }
            if (dampfrOut.readBytes().contentEquals(javaOut.readBytes())) {
                passed += name
                if (name !in known) newlyPassing += name
            } else {
                val diff = ProcessBuilder("diff", "-u", javaOut.absolutePath, dampfrOut.absolutePath)
                    .redirectOutput(outDir.resolve("$name.diff.txt")).redirectErrorStream(true).start()
                diff.waitFor()
                val msg = "mismatch (see build/dampfrFrameLayoutDiff/$name.diff.txt)"
                if (name in known) failedKnown += name to msg else failedOther += name to msg
            }
        }

        println()
        println("dampfrFrameLayoutDiff: ${execTests.size} C tests scanned, ${passed.size} byte-identical, ${skipped.size} skipped.")
        println("  known-passing (must stay green): ${passed.count { it in known }} of ${known.size}")
        if (newlyPassing.isNotEmpty()) {
            println("  newly passing (candidates for frame-layout-known-passing.txt): ${newlyPassing.size}")
            newlyPassing.sorted().forEach { println("    + $it") }
        }
        if (failedOther.isNotEmpty()) {
            println("  not yet passing (${failedOther.size}):")
            failedOther.sortedBy { it.first }.take(20).forEach { (n, m) -> println("    - $n  $m") }
            if (failedOther.size > 20) println("    ... (${failedOther.size - 20} more)")
        }
        if (failedKnown.isNotEmpty()) {
            println()
            println("REGRESSED known-passing tests (${failedKnown.size}):")
            failedKnown.sortedBy { it.first }.forEach { (n, m) -> println("    * $n  $m") }
            throw GradleException("dampfrFrameLayoutDiff: ${failedKnown.size} regression(s) in known-passing tests")
        }
        val missing = known - passed.toSet()
        if (missing.isNotEmpty()) {
            throw GradleException("dampfrFrameLayoutDiff: known-passing tests not found or passed: ${missing.sorted()}")
        }
    }
}

// dampfrTimingDiff: Java TimingDump runs the full MirCodeGen pipeline, dumps Timing.of bounds to
// stdout, and writes a bundle file (MIR + LIR + loopBounds/order sidecar) that dampfr reads.
// `dampfr-dump timing <bundle>` computes dampfr's Timing.of bounds from the same inputs and
// writes to stdout; a byte-for-byte match proves the Rust port of Timing.of agrees with Java
// on Java's own post-selection LIR. Gated by compiler/dampfr/codegen/timing-known-passing.txt.
val dampfrCodegenTimingKnownPassing = dampfrCodegenDir.file("timing-known-passing.txt").asFile
val dampfrTimingDiff = tasks.register("dampfrTimingDiff") {
    group = "verification"
    description = "Diffs dampfr's Timing.of bounds against dampf.backend.Timing on every exec test"
    inputs.dir(dampfrCodegenDir.dir("src"))
    inputs.file(dampfrCodegenDir.file("Cargo.toml"))
    inputs.file(dampfrWorkspace.file("Cargo.toml"))
    inputs.file(dampfrCodegenDir.file("java-side/TimingDump.java"))
    inputs.file(dampfrCodegenTimingKnownPassing)
    inputs.files(execDir.listFiles { f -> f.name.endsWith(".c") })
    outputs.dir(layout.buildDirectory.dir("dampfrTimingDiff"))
    dependsOn(":dampf:compileJava", ":dampf:processResources")
    onlyIf { cargoAvailable() }
    doLast {
        val dampfrCodegenDirFile = dampfrCodegenDir.asFile
        val cargoStatus = ProcessBuilder("cargo", "build", "--release")
            .directory(dampfrCodegenDirFile).inheritIO().start().waitFor()
        if (cargoStatus != 0) {
            throw GradleException("cargo build --release failed (exit $cargoStatus)")
        }
        val dampfrBin = dampfrWorkspace.asFile.resolve("target/release/dampfr-dump")
        if (!dampfrBin.canExecute()) {
            throw GradleException("dampfr binary not found at $dampfrBin")
        }

        val classpathRoots = listOf(
            rootProject.file("compiler/dampf/build/classes/java/main"),
            rootProject.file("compiler/dampf/build/resources/main"),
        )
        val gradleCaches = file(System.getProperty("user.home")).resolve(".gradle/caches")
        val antlr = fileTree(gradleCaches) { include("**/antlr4-runtime-*.jar") }.files.firstOrNull()
            ?: throw GradleException("antlr4-runtime jar not in ~/.gradle/caches")
        val cp = (classpathRoots + antlr).joinToString(File.pathSeparator) { it.absolutePath }

        val javaSideDir = dampfrCodegenDirFile.resolve("java-side")
        val javaSideSrc = javaSideDir.resolve("TimingDump.java")
        val javaSideClass = javaSideDir.resolve("dampf/backend/TimingDump.class")
        if (!javaSideClass.exists() || javaSideClass.lastModified() < javaSideSrc.lastModified()) {
            val javacStatus = ProcessBuilder("javac", "-cp", cp, "-d", javaSideDir.absolutePath, javaSideSrc.absolutePath)
                .inheritIO().start().waitFor()
            if (javacStatus != 0) {
                throw GradleException("javac on TimingDump.java failed (exit $javacStatus)")
            }
        }
        val runCp = "${javaSideDir.absolutePath}${File.pathSeparator}$cp"

        val known = dampfrCodegenTimingKnownPassing.readLines()
            .map { it.trim() }
            .filter { it.isNotBlank() && !it.startsWith("#") }
            .toSet()
        val execTests = (execDir.listFiles { f -> f.name.endsWith(".c") } ?: emptyArray()).toList().sortedBy { it.name }
        val outDir = layout.buildDirectory.dir("dampfrTimingDiff").get().asFile
        outDir.mkdirs()

        val passed = mutableListOf<String>()
        val skipped = mutableListOf<String>()
        val failedKnown = mutableListOf<Pair<String, String>>()
        val failedOther = mutableListOf<Pair<String, String>>()
        val newlyPassing = mutableListOf<String>()

        val runs = inParallel(execTests) { c ->
            val name = c.nameWithoutExtension
            val bundle = outDir.resolve("$name.bundle.txt")   // (dampfr reads what Java writes here)
            val java = runInto(outDir.resolve("$name.java.txt"), javaForOneProgram +
                listOf("-cp", runCp, "dampf.backend.TimingDump", c.absolutePath, "--bundle", bundle.absolutePath,
                    rootProject.file("lib/include").absolutePath))
            java to if (java.first != 0 || !bundle.exists()) null
                else runInto(outDir.resolve("$name.dampfr.txt"), listOf(dampfrBin.absolutePath, "timing", bundle.absolutePath))
        }
        for ((c, ran) in execTests.zip(runs)) {
            val name = c.nameWithoutExtension
            val dampfrOut = outDir.resolve("$name.dampfr.txt")
            val javaOut = outDir.resolve("$name.java.txt")
            val (jc, jerr) = ran.first
            if (jc == 2) {
                skipped += name
                if (name in known) failedKnown += name to "dampf TimingDump skipped (${jerr.lines().firstOrNull()?.take(200) ?: ""})"
                continue
            }
            val dampfrRan = ran.second
            if (dampfrRan == null) {
                val msg = "dampf TimingDump exit $jc: ${jerr.lines().firstOrNull()?.take(200) ?: ""}"
                if (name in known) failedKnown += name to msg else failedOther += name to msg
                continue
            }
            val (rc, rerr) = dampfrRan
            if (rc != 0) {
                val msg = "dampfr exit $rc: ${rerr.lines().firstOrNull()?.take(200) ?: ""}"
                if (name in known) failedKnown += name to msg else failedOther += name to msg
                continue
            }
            if (dampfrOut.readBytes().contentEquals(javaOut.readBytes())) {
                passed += name
                if (name !in known) newlyPassing += name
            } else {
                val diff = ProcessBuilder("diff", "-u", javaOut.absolutePath, dampfrOut.absolutePath)
                    .redirectOutput(outDir.resolve("$name.diff.txt")).redirectErrorStream(true).start()
                diff.waitFor()
                val msg = "mismatch (see build/dampfrTimingDiff/$name.diff.txt)"
                if (name in known) failedKnown += name to msg else failedOther += name to msg
            }
        }

        println()
        println("dampfrTimingDiff: ${execTests.size} C tests scanned, ${passed.size} byte-identical, ${skipped.size} skipped.")
        println("  known-passing (must stay green): ${passed.count { it in known }} of ${known.size}")
        if (newlyPassing.isNotEmpty()) {
            println("  newly passing (candidates for timing-known-passing.txt): ${newlyPassing.size}")
            newlyPassing.sorted().forEach { println("    + $it") }
        }
        if (failedOther.isNotEmpty()) {
            println("  not yet passing (${failedOther.size}):")
            failedOther.sortedBy { it.first }.take(20).forEach { (n, m) -> println("    - $n  $m") }
            if (failedOther.size > 20) println("    ... (${failedOther.size - 20} more)")
        }
        if (failedKnown.isNotEmpty()) {
            println()
            println("REGRESSED known-passing tests (${failedKnown.size}):")
            failedKnown.sortedBy { it.first }.forEach { (n, m) -> println("    * $n  $m") }
            throw GradleException("dampfrTimingDiff: ${failedKnown.size} regression(s) in known-passing tests")
        }
        val missing = known - passed.toSet()
        if (missing.isNotEmpty()) {
            throw GradleException("dampfrTimingDiff: known-passing tests not found or passed: ${missing.sorted()}")
        }
    }
}

// dampfrLirDiff and dampfrLirRawMirDiff: for every exec test and every compiler/dampfr/codegen/fixtures/*.c, run
// Java's LirDump (frontend + MIR + MirCodeGen → LPrinter) and `dampfr-dump lir-dump`, and
// diff the LIR text byte-for-byte. Each is gated by a list of its own: a `.c` name in it is a test
// whose LIR from dampfr must match Java's; the rest of the corpus is reported informationally.
//
// dampfrLirDiff is the one that counts: both sides select code from optimised MIR, as dampf.Compiler
// does. dampfrLirRawMirDiff switches the MIR optimizer off on both sides. dampf never generates
// that code; the comparison only shows selection more shapes of MIR.
fun registerDampfrLirDiff(
    taskName: String,
    pipeline: String,
    knownPassingFileName: String,
    flags: List<String> = listOf(),
) = tasks.register(taskName) {
    val dampfrCodegenLirKnownPassing = dampfrCodegenDir.file(knownPassingFileName).asFile
    // dampf's own headers, for Java: without the property it unpacks them to /tmp/dampf-include<random>,
    // and that path ends up in the LIR text. dampfr finds them here.
    val ownHeaders = rootProject.file("compiler/dampf/src/main/resources/dampf/include")
    group = "verification"
    description = "Diffs dampfr's LIR ($pipeline) against dampf's on every exec test and fixture"
    inputs.dir(dampfrCodegenDir.dir("src"))
    inputs.file(dampfrCodegenDir.file("Cargo.toml"))
    inputs.file(dampfrWorkspace.file("Cargo.toml"))
    val javaSide = listOf("AsmPrograms", "LirDump").map { dampfrCodegenDir.file("java-side/$it.java").asFile }
    inputs.files(javaSide)
    inputs.dir(ownHeaders)
    inputs.file(dampfrCodegenLirKnownPassing)
    inputs.files(execDir.listFiles { f -> f.name.endsWith(".c") })
    inputs.files(fileTree(execDir) { include("asm/*.s") })   // (DAMPF_ASM)
    if (dampfrCodegenFixturesDir.exists()) {
        inputs.files(dampfrCodegenFixturesDir.listFiles { f -> f.name.endsWith(".c") })
    }
    outputs.dir(layout.buildDirectory.dir(taskName))
    dependsOn(":dampf:compileJava", ":dampf:processResources")
    onlyIf { cargoAvailable() }
    doLast {
        val dampfrCodegenDirFile = dampfrCodegenDir.asFile
        val cargoStatus = ProcessBuilder("cargo", "build", "--release")
            .directory(dampfrCodegenDirFile).inheritIO().start().waitFor()
        if (cargoStatus != 0) {
            throw GradleException("cargo build --release failed (exit $cargoStatus)")
        }
        val dampfrBin = dampfrWorkspace.asFile.resolve("target/release/dampfr-dump")
        if (!dampfrBin.canExecute()) {
            throw GradleException("dampfr binary not found at $dampfrBin")
        }

        val classpathRoots = listOf(
            rootProject.file("compiler/dampf/build/classes/java/main"),
            rootProject.file("compiler/dampf/build/resources/main"),
        )
        val gradleCaches = file(System.getProperty("user.home")).resolve(".gradle/caches")
        val antlr = fileTree(gradleCaches) { include("**/antlr4-runtime-*.jar") }.files.firstOrNull()
            ?: throw GradleException("antlr4-runtime jar not in ~/.gradle/caches")
        val cp = (classpathRoots + antlr).joinToString(File.pathSeparator) { it.absolutePath }

        val javaSideDir = dampfrCodegenDirFile.resolve("java-side")
        val javaSideClasses = listOf("dampf/AsmPrograms.class", "dampf/backend/LirDump.class").map { javaSideDir.resolve(it) }
        if (javaSideClasses.any { c -> !c.exists() || javaSide.any { c.lastModified() < it.lastModified() } }) {
            val javacStatus = ProcessBuilder(listOf("javac", "-cp", cp, "-d", javaSideDir.absolutePath) + javaSide.map { it.absolutePath })
                .inheritIO().start().waitFor()
            if (javacStatus != 0) {
                throw GradleException("javac on ${javaSide.joinToString { it.name }} failed (exit $javacStatus)")
            }
        }
        val runCp = "${javaSideDir.absolutePath}${File.pathSeparator}$cp"

        val known = dampfrCodegenLirKnownPassing.readLines()
            .map { it.trim() }
            .filter { it.isNotBlank() && !it.startsWith("#") }
            .toSet()
        val execFiles = (execDir.listFiles { f -> f.name.endsWith(".c") } ?: emptyArray()).toList()
        val fixtureFiles = (dampfrCodegenFixturesDir.listFiles { f -> f.name.endsWith(".c") } ?: emptyArray()).toList()
        val cTests = (execFiles + fixtureFiles).sortedBy { it.name }
        val outDir = layout.buildDirectory.dir(taskName).get().asFile
        outDir.mkdirs()

        val passed = mutableListOf<String>()
        val skipped = mutableListOf<String>()
        val failedKnown = mutableListOf<Pair<String, String>>()
        val failedOther = mutableListOf<Pair<String, String>>()
        val newlyPassing = mutableListOf<String>()

        val kitInclude = rootProject.file("lib/include").absolutePath
        val runs = inParallel(cTests) { c ->
            val name = c.nameWithoutExtension
            runInto(outDir.resolve("$name.java.txt"), javaForOneProgram + listOf("-Ddampf.include=${ownHeaders.absolutePath}",
                "-cp", runCp, "dampf.backend.LirDump") + flags + listOf(c.absolutePath, kitInclude)) to
                runInto(outDir.resolve("$name.dampfr.txt"), listOf(dampfrBin.absolutePath, "lir-dump",
                    "--headers-dir", ownHeaders.absolutePath, "-I", kitInclude) + flags + c.absolutePath)
        }
        for ((c, ran) in cTests.zip(runs)) {
            val name = c.nameWithoutExtension
            val dampfrOut = outDir.resolve("$name.dampfr.txt")
            val javaOut = outDir.resolve("$name.java.txt")
            val (jc, jerr) = ran.first
            val (rc, rerr) = ran.second
            if (jc == 2) {
                skipped += name
                if (name in known) failedKnown += name to "dampf LirDump skipped (${jerr.lines().firstOrNull()?.take(200) ?: ""})"
                continue
            }
            if (jc != 0) {
                val msg = "dampf LirDump exit $jc: ${jerr.lines().firstOrNull()?.take(200) ?: ""}"
                if (name in known) failedKnown += name to msg else failedOther += name to msg
                continue
            }
            if (rc == 2) {
                skipped += name
                if (name in known) failedKnown += name to "dampfr skipped (${rerr.lines().firstOrNull()?.take(200) ?: ""})"
                continue
            }
            if (rc != 0) {
                val msg = "dampfr exit $rc: ${rerr.lines().firstOrNull()?.take(200) ?: ""}"
                if (name in known) failedKnown += name to msg else failedOther += name to msg
                continue
            }
            if (dampfrOut.readBytes().contentEquals(javaOut.readBytes())) {
                passed += name
                if (name !in known) newlyPassing += name
            } else {
                val diff = ProcessBuilder("diff", "-u", javaOut.absolutePath, dampfrOut.absolutePath)
                    .redirectOutput(outDir.resolve("$name.diff.txt")).redirectErrorStream(true).start()
                diff.waitFor()
                val msg = "mismatch (see build/$taskName/$name.diff.txt)"
                if (name in known) failedKnown += name to msg else failedOther += name to msg
            }
        }

        println()
        println("$taskName ($pipeline): ${cTests.size} C tests scanned, ${passed.size} byte-identical, ${skipped.size} skipped.")
        println("  known-passing (must stay green): ${passed.count { it in known }} of ${known.size}")
        if (newlyPassing.isNotEmpty()) {
            println("  newly passing (candidates for $knownPassingFileName): ${newlyPassing.size}")
            newlyPassing.sorted().forEach { println("    + $it") }
        }
        if (failedOther.isNotEmpty()) {
            println("  not yet passing (${failedOther.size}):")
            failedOther.sortedBy { it.first }.forEach { (n, m) -> println("    - $n  $m") }
        }
        if (failedKnown.isNotEmpty()) {
            println()
            println("REGRESSED known-passing tests (${failedKnown.size}):")
            failedKnown.sortedBy { it.first }.forEach { (n, m) -> println("    * $n  $m") }
            throw GradleException("$taskName: ${failedKnown.size} regression(s) in known-passing tests")
        }
        val missing = known - passed.toSet()
        if (missing.isNotEmpty()) {
            throw GradleException("$taskName: known-passing tests not found or passed: ${missing.sorted()}")
        }
    }
}

val dampfrLirDiff = registerDampfrLirDiff(
    taskName = "dampfrLirDiff",
    pipeline = "optimised MIR, as dampf compiles",
    knownPassingFileName = "lir-known-passing.txt",
)
val dampfrLirRawMirDiff = registerDampfrLirDiff(
    taskName = "dampfrLirRawMirDiff",
    pipeline = "RAW MIR, the optimizer off: not what dampf compiles",
    knownPassingFileName = "lir-raw-mir-known-passing.txt",
    flags = listOf("--raw-mir"),
)

// dampfrLirRunDiff: does dampfr's code compute the right values? For every exec test the functions of
// dampf's ROM are replaced by those of `dampfr-dump lir-dump`, the ROM is linked again and runs in
// dampf's emulator, and the globals are compared with the PC's (clang), as ExecutionTest does.
// java-side/LirRun.java does all of it and explains it. The same exchange with Java's LIR is the
// control: if it fails, the harness is broken and the task fails. Gated by lir-run-known-passing.txt.
//
// A program with interrupt handlers also runs under java-side/InterruptCheck.java: an interrupt may
// not touch what the main code holds. fixtures/interrupts/*.c run with an interrupt before every
// instruction of their main code.
//
// dampfrLirRawMirRunDiff is the same with the MIR optimizer off. It has no list and only reports, so
// it is not part of `check`: run it by hand.
fun registerDampfrLirRunDiff(taskName: String, descriptionText: String, raw: Boolean) = tasks.register(taskName) {
    val knownRight = dampfrCodegenDir.file("lir-run-known-passing.txt").asFile
    val javaSide = listOf("AsmPrograms", "LirDump", "InterruptCheck", "LirRun").map { dampfrCodegenDir.file("java-side/$it.java").asFile }
    val classes = layout.buildDirectory.dir("$taskName/classes")
    val results = layout.buildDirectory.dir("$taskName/results")
    group = "verification"
    description = descriptionText
    listOf("frontend", "mir", "codegen").forEach {
        inputs.dir(dampfrWorkspace.dir("$it/src"))
        inputs.file(dampfrWorkspace.file("$it/Cargo.toml"))
    }
    inputs.file(dampfrWorkspace.file("Cargo.toml"))
    inputs.files(javaSide)
    val interruptFixtures = dampfrCodegenFixturesDir.resolve("interrupts")
    inputs.dir(interruptFixtures)
    if (!raw) inputs.file(knownRight)
    inputs.dir(execDir)
    inputs.dir(rootProject.file("lib/include"))
    inputs.files(listOf("classes/java/main", "classes/java/test", "resources/main").map { rootProject.file("compiler/dampf/build/$it") })
    outputs.dir(layout.buildDirectory.dir(taskName))
    dependsOn(":dampf:testClasses")
    onlyIf { cargoAvailable() }
    doLast {
        fun run(what: String, vararg command: String, directory: File = rootProject.projectDir) {
            // (through println: the daemon's own standard output does not reach the console)
            val process = ProcessBuilder(*command).directory(directory).redirectErrorStream(true).start()
            process.inputStream.bufferedReader().forEachLine { println(it) }
            val exit = process.waitFor()
            if (exit != 0) {
                throw GradleException("$taskName: $what (exit $exit)")
            }
        }
        run("cargo build --release failed", "cargo", "build", "--release", directory = dampfrCodegenDir.asFile)
        val antlr = fileTree(file(System.getProperty("user.home")).resolve(".gradle/caches")) { include("**/antlr4-runtime-*.jar") }
            .files.firstOrNull() ?: throw GradleException("antlr4-runtime jar not in ~/.gradle/caches")
        // with the execution tests' own classes: the PC's values and the emulator come from them
        val cp = (listOf("classes/java/main", "classes/java/test", "resources/main")
            .map { rootProject.file("compiler/dampf/build/$it") } + antlr).joinToString(File.pathSeparator) { it.absolutePath }
        val classesDir = classes.get().asFile.absolutePath
        run("javac on java-side failed", "javac", "-cp", cp, "-d", classesDir, *javaSide.map { it.absolutePath }.toTypedArray())
        run("dampfr's code computes wrong results in a listed test, or the control failed; see above",
            "java", "-Ddampf.include=compiler/dampf/src/main/resources/dampf/include",
            "-cp", "$classesDir${File.pathSeparator}$cp", "dampf.exec.LirRun",
            *(if (raw) arrayOf("--raw-mir") else arrayOf()),
            dampfrWorkspace.file("target/release/dampfr-dump").asFile.absolutePath,
            execDir.absolutePath, interruptFixtures.absolutePath, results.get().asFile.absolutePath,
            *(if (raw) arrayOf() else arrayOf(knownRight.absolutePath)))
    }
}

val dampfrLirRunDiff = registerDampfrLirRunDiff("dampfrLirRunDiff",
    "Runs dampfr's LIR (optimised MIR, as dampf compiles) of every exec test in dampf's emulator", raw = false)
registerDampfrLirRunDiff("dampfrLirRawMirRunDiff",
    "Runs dampfr's LIR (RAW MIR, the optimizer off) of every exec test in dampf's emulator; only reports", raw = true)

// dampfrExamplesDiff: every example built by dampf and by `dampfr build` from the same argument
// file, the one the kit's build writes. The ROMs of compiler/dampfr/codegen/examples-known-passing.txt must be
// identical, with the files beside them, the timing report too; of the others only the functions' code may differ, and their
// check.txt must play the same in dampf's emulator. compiler/dampfr/codegen/java-side/ExampleDiff.java does it.
// -PexampleJobs=1 builds one at a time, for the compile times it prints.
val dampfrExamplesDiff = tasks.register("dampfrExamplesDiff") {
    group = "verification"
    description = "Builds every example with dampf and with dampfr, compares the ROMs and plays the checks"
    val javaSide = dampfrCodegenDir.file("java-side/ExampleDiff.java").asFile
    val known = dampfrCodegenDir.file("examples-known-passing.txt").asFile
    val headers = rootProject.file("compiler/dampf/src/main/resources/dampf/include")
    val jobs = (findProperty("exampleJobs") ?: Runtime.getRuntime().availableProcessors()).toString()
    val classpathRoots = listOf("compiler/dampf", "cli").flatMap { listOf("$it/build/classes/java/main", "$it/build/resources/main") }
        .map { rootProject.file(it) }
    inputs.property("jobs", jobs)
    listOf("frontend", "mir", "emu", "codegen").forEach {
        inputs.dir(dampfrWorkspace.dir("$it/src"))
        inputs.file(dampfrWorkspace.file("$it/Cargo.toml"))
    }
    inputs.file(dampfrWorkspace.file("Cargo.toml"))
    inputs.files(javaSide, known)
    inputs.files(classpathRoots)
    inputs.dir(rootProject.file("lib"))
    inputs.files(fileTree("examples") { exclude("*/build/**") })
    outputs.dir(layout.buildDirectory.dir("dampfrExamplesDiff"))
    dependsOn(":dampf:classes", ":cli:classes")
    onlyIf { cargoAvailable() }
    doLast {
        fun run(what: String, vararg command: String, directory: File = rootProject.projectDir) {
            val process = ProcessBuilder(*command).directory(directory).redirectErrorStream(true).start()
            process.inputStream.bufferedReader().forEachLine { println(it) }
            val exit = process.waitFor()
            if (exit != 0) {
                throw GradleException("dampfrExamplesDiff: $what (exit $exit)")
            }
        }
        run("cargo build --release failed", "cargo", "build", "--release", directory = dampfrCodegenDir.asFile)
        val antlr = fileTree(file(System.getProperty("user.home")).resolve(".gradle/caches")) { include("**/antlr4-runtime-*.jar") }
            .files.firstOrNull() ?: throw GradleException("antlr4-runtime jar not in ~/.gradle/caches")
        val cp = (classpathRoots + antlr).joinToString(File.pathSeparator) { it.absolutePath }
        val outDir = layout.buildDirectory.dir("dampfrExamplesDiff").get().asFile
        outDir.deleteRecursively()
        val classes = outDir.resolve("classes")
        run("javac on java-side failed", "javac", "-cp", cp, "-d", classes.path, javaSide.path)
        run("an example regressed or is wrong; see above", "java", "-Ddampf.include=$headers", "-cp", "$classes${File.pathSeparator}$cp",
            "superdevkit.project.ExampleDiff", outDir.resolve("examples").path,
            dampfrWorkspace.file("target/release/dampfr").asFile.path, headers.path, known.path, jobs)
    }
}

// dampfrRefusedDiff: what dampf refuses, dampfr refuses as well, and what dampf warns about, it
// warns about: the whole output of `build` must be the same text, places included, and the exit code.
// The cases: compiler/dampfr/codegen/fixtures/refused (every error and warning of dampf in every-error.txt, the
// programs of Java's tests of its errors in java-tests.txt, dampf's own faults, and programs that are a
// file: interrupt handlers, budgets, the IRQ's window, assembly that does not do what its C body does),
// the warnings test, and the execution tests and random programs (seeds 1 to 10; -PrefusedSeeds=N: 1 to
// N), which dampf accepts and dampfr must not refuse. compiler/dampfr/codegen/java-side/RefusedDump.java makes Java's
// side. The programs that are a file also go through `compile`, and their timing reports are compared.
// The text of an error where a file is no C at all is ANTLR's, so only the line and the exit code are
// compared. Where dampf itself is wrong, expected-differences.txt names the case and says what dampfr does
// instead; nothing else may differ, and a case in that list must.
val dampfrRefusedDiff = tasks.register("dampfrRefusedDiff") {
    group = "verification"
    description = "Checks that dampfr refuses the programs dampf refuses, with the same messages"
    val refused = dampfrCodegenFixturesDir.resolve("refused")
    val tests = rootProject.file("compiler/dampf/src/test")
    val javaSide = listOf(dampfrCodegenDir.file("java-side/RefusedDump.java").asFile,
        tests.resolve("java/dampf/exec/RandomProgram.java"), tests.resolve("java/dampf/exec/RandomLoopProgram.java"))
    val accepted = listOf("warnings", "exec").map { tests.resolve("resources/$it") }
    val seeds = (findProperty("refusedSeeds") ?: "10").toString()
    inputs.property("seeds", seeds)
    listOf("frontend", "mir", "emu", "codegen").forEach { inputs.dir(dampfrWorkspace.dir("$it/src")) }
    (accepted + refused + rootProject.file("lib/include")).forEach { inputs.dir(it) }
    inputs.files(javaSide)
    outputs.dir(layout.buildDirectory.dir("dampfrRefusedDiff"))
    dependsOn(":dampf:compileJava", ":dampf:processResources")
    onlyIf { cargoAvailable() }
    doLast {
        fun run(what: String, vararg command: String, directory: File = rootProject.projectDir) {
            val process = ProcessBuilder(*command).directory(directory).redirectErrorStream(true).start()
            process.inputStream.bufferedReader().forEachLine { println(it) }
            val exit = process.waitFor()
            if (exit != 0) {
                throw GradleException("dampfrRefusedDiff: $what (exit $exit)")
            }
        }
        run("cargo build --release failed", "cargo", "build", "--release", directory = dampfrCodegenDir.asFile)
        val antlr = fileTree(file(System.getProperty("user.home")).resolve(".gradle/caches")) { include("**/antlr4-runtime-*.jar") }
            .files.firstOrNull() ?: throw GradleException("antlr4-runtime jar not in ~/.gradle/caches")
        val compiled = rootProject.file("compiler/dampf/build")
        val cp = listOf(compiled.resolve("classes/java/main"), compiled.resolve("resources/main"), antlr)
            .joinToString(File.pathSeparator) { it.absolutePath }
        val out = layout.buildDirectory.dir("dampfrRefusedDiff").get().asFile
        out.deleteRecursively()
        val classes = out.resolve("classes")
        val results = out.resolve("cases")
        results.mkdirs()
        val kit = rootProject.file("lib/include").path
        val headers = compiled.resolve("resources/main/dampf/include").path
        val programs = (accepted + refused).flatMap { it.listFiles { f -> f.name.endsWith(".c") }!!.sorted() }
        run("javac on java-side failed", "javac", "-cp", cp, "-d", classes.path, *javaSide.map { it.path }.toTypedArray())
        run("RefusedDump failed", "java", "-cp", "$classes${File.pathSeparator}$cp", "dampf.exec.RefusedDump", results.path, kit, seeds,
            *listOf("java-tests", "every-error", "java-faults").map { refused.resolve("$it.txt").path }.toTypedArray(), *programs.map { it.path }.toTypedArray())

        val dampfrBin = dampfrWorkspace.file("target/release/dampfr").asFile.path
        val counts = sortedMapOf<String, Int>()
        val differ = mutableListOf<String>()
        val expected = refused.resolve("expected-differences.txt").readLines().filter { '\t' in it }
            .associateTo(mutableMapOf()) { it.substringBefore('\t') to it.substringAfter('\t') }
        val cases = results.resolve("index.txt").readLines()
        fun build(fields: List<String>): Pair<String, Int> {
            val folder = results.resolve(fields[0])
            val process = ProcessBuilder(listOf(dampfrBin, "build", "-I", kit, "--headers-dir", headers, "--entry", "test_main",
                "-o", folder.resolve("dampfr.sfc").path) + fields.drop(2)).redirectErrorStream(true).start()
            val dampfr = process.inputStream.bufferedReader().readLines().filterNot { it.startsWith("wrote ") }.joinToString("\n")
            val exit = process.waitFor()
            folder.resolve("dampfr.txt").writeText(dampfr)
            return dampfr to exit
        }
        val indexed = cases.map { it.split('\t') }
        for ((fields, result) in indexed.zip(inParallel(indexed) { build(it) })) {
            val (n, name) = fields
            val folder = results.resolve(n)
            val (dampfr, exit) = result
            val dampf = folder.resolve("dampf.txt").readText().removeSuffix("\n")
            fun line(text: String) = text.lineSequence().first().split(':').take(2)
            val instead = expected.remove(name)
            val did = if (exit == 0 && dampfr.isEmpty()) "compiles" else dampfr.lineSequence().first().replace("$folder/", "")
            val dampfExit = folder.resolve("dampf.exit").readText()
            val (kind, same) = if (instead != null) {
                "faults of dampf" to (did == instead && (dampfExit == "3" && exit in 0..1 || dampfExit == "0" && exit == 1))
            } else when (dampfExit) {
                "0" -> (if (dampf.isEmpty()) "accepted" else "warnings") to (exit == 0 && dampfr == dampf)
                "1" -> "errors" to (exit == 1 && dampfr == dampf)
                "2" -> "not C (line only)" to (exit == 1 && line(dampfr) == line(dampf))
                else -> "errors" to (exit == 1 && dampfr.removePrefix("dampf: ") == dampf.removePrefix("java.lang.IllegalStateException: "))
            }
            counts.merge(kind, 1, Int::plus)
            if (!same) {
                differ += "$name (${folder.name}/dampf.txt, dampfr.txt: exit $exit)\n      dampf: ${dampf.lineSequence().first()}" +
                    "\n      dampfr:  ${dampfr.lineSequence().first()}"
            }
        }
        expected.keys.forEach { differ += "$it: in expected-differences.txt, but no case has that name" }
        // The .c files in fixtures/refused once more, through `compile` as well, and with the message of an
        // exception dampf ends with: the first line, without what differs between the compilers.
        fun refusal(vararg command: String): String {
            val p = ProcessBuilder(*command).redirectErrorStream(true).start()
            val text = p.inputStream.bufferedReader().readText()
            if (p.waitFor() == 0) return "compiled"
            return text.lineSequence().first()
                .removePrefix("Exception in thread \"main\" java.lang.IllegalStateException: ").removePrefix("skip: ").removePrefix("dampf: ")
                .replace(Regex("(:\\d+):\\d+: (?:error|parse|check): "), "$1: ").replace(Regex("(\\.c:\\d+):\\d+$"), "$1")
        }
        val files = refused.listFiles { f -> f.name.endsWith(".c") }!!.sortedBy { it.name }
        val wrong = inParallel(files) { c ->
            val folder = results.resolve(c.nameWithoutExtension)
            folder.mkdirs()
            // the timing report, which is there if the program is refused for its time
            fun report(compiler: String): String {
                val file = folder.resolve("$compiler.timing.txt")
                return if (file.exists()) file.readText().also { file.delete() } else "none"
            }
            val dampf = refusal(*javaForOneProgram.toTypedArray(), "-cp", cp, "dampf.Main", "build",
                "-o", folder.resolve("dampf.sfc").absolutePath, "--entry", "test_main", "-I", kit, c.absolutePath)
            val dampfReport = report("dampf")
            val dampfr = listOf("compile", "build").associateWith { command ->
                refusal(dampfrBin, command, "-I", kit, "--entry", "test_main", "-o", folder.resolve("dampfr.sfc").absolutePath, c.absolutePath)
                    .let { if (report("dampfr") == dampfReport) it else "$it (and another timing report)" }
            }
            if (dampf != "compiled" && dampfr.values.all { it == dampf }) null
            else "${c.name}\n      dampf: $dampf" + dampfr.map { (command, text) -> "\n      dampfr $command: $text" }.joinToString("")
        }.filterNotNull()
        println()
        println("dampfrRefusedDiff: ${cases.size - differ.size} of ${cases.size} programs as in dampf; " +
            counts.entries.joinToString { "${it.value} ${it.key}" })
        println("  and ${files.size - wrong.size} of ${files.size} files of fixtures/refused refused by compile and build as by dampf")
        differ += wrong
        if (differ.isNotEmpty()) {
            println("  DIFFER (files in build/dampfrRefusedDiff/cases):")
            differ.take(30).forEach { println("    * $it") }
            throw GradleException("dampfrRefusedDiff: ${differ.size} program(s) differ")
        }
    }
}

// dampfrArgumentsDiff: command lines of `build` in both compilers: --replace, --opt-limit and the check of
// assembly against its C body. For every line of compiler/dampfr/codegen/fixtures/arguments/cases.txt what they
// print, their exit code and the ROM must be the same.
val dampfrArgumentsDiff = tasks.register("dampfrArgumentsDiff") {
    val fixtures = dampfrCodegenFixturesDir
    val cases = fixtures.resolve("arguments/cases.txt")
    group = "verification"
    description = "Runs the command lines of fixtures/arguments/cases.txt in dampf and in dampfr and compares all they do"
    listOf("frontend", "mir", "emu", "codegen").forEach { inputs.dir(dampfrWorkspace.dir("$it/src")) }
    inputs.dir(fixtures)
    inputs.dir(execDir)
    outputs.dir(layout.buildDirectory.dir("dampfrArgumentsDiff"))
    dependsOn(":dampf:compileJava", ":dampf:processResources")
    onlyIf { cargoAvailable() }
    doLast {
        val cargoStatus = ProcessBuilder("cargo", "build", "--release")
            .directory(dampfrCodegenDir.asFile).inheritIO().start().waitFor()
        if (cargoStatus != 0) {
            throw GradleException("cargo build --release failed (exit $cargoStatus)")
        }
        val antlr = fileTree(file(System.getProperty("user.home")).resolve(".gradle/caches")) { include("**/antlr4-runtime-*.jar") }
            .files.firstOrNull() ?: throw GradleException("antlr4-runtime jar not in ~/.gradle/caches")
        val cp = (listOf("classes/java/main", "resources/main").map { rootProject.file("compiler/dampf/build/$it") } + antlr)
            .joinToString(File.pathSeparator) { it.absolutePath }
        val out = layout.buildDirectory.dir("dampfrArgumentsDiff").get().asFile
        val kit = rootProject.file("lib/include").absolutePath
        val compilers = listOf(javaForOneProgram + listOf("-cp", cp, "dampf.Main"),
            listOf(dampfrWorkspace.file("target/release/dampfr").asFile.absolutePath))

        // what a compiler prints for the case, its exit code and its ROM; both compilers get the same
        // folder, one after the other, because its path can be in what they print
        fun result(compiler: List<String>, case: String, folder: File): Pair<String, ByteArray?> {
            val (variables, arguments) = case.split(" ").partition { it.matches(Regex("[A-Z_]+=.*")) }
            folder.deleteRecursively()
            folder.mkdirs()
            val rom = folder.resolve("out.sfc")
            val process = ProcessBuilder(compiler + listOf("build", "-I", kit, "--entry", "test_main", "-o", rom.absolutePath) + arguments)
                .directory(cases.parentFile).redirectErrorStream(true)
            process.environment().keys.removeAll { it.startsWith("DAMPF_") }
            variables.forEach { process.environment()[it.substringBefore("=")] = it.substringAfter("=") }
            val running = process.start()
            val text = running.inputStream.bufferedReader().readText().replace("usage: dampfr", "usage: dampf")
                .lineSequence().takeWhile { !it.startsWith("usage: ") }.joinToString("\n")
            return "$text\nexit ${running.waitFor()}" to rom.takeIf { it.exists() }?.readBytes()
        }
        val lines = cases.readLines().filter { it.isNotBlank() && !it.startsWith("#") }
        out.deleteRecursively()
        val results = inParallel(lines.withIndex().toList()) { (i, case) -> compilers.map { result(it, case, out.resolve("${i + 1}")) } }
        val wrong = lines.zip(results).mapNotNull { (case, both) ->
            val (dampf, dampfr) = both
            when {
                dampf.first != dampfr.first -> "$case\n--- dampf:\n${dampf.first}\n--- dampfr:\n${dampfr.first}"
                !(dampf.second contentEquals dampfr.second) -> "$case\n    another ROM"
                else -> null
            }
        }
        println()
        println("dampfrArgumentsDiff: ${lines.size - wrong.size} of ${lines.size} command lines do the same in both compilers")
        wrong.forEach { println("    * $it") }
        if (wrong.isNotEmpty()) {
            throw GradleException("dampfrArgumentsDiff: ${wrong.size} command line(s) differ; see above")
        }
    }
}

// dampfrEmuDiff: the ROMs dampf makes of the exec tests (dampfrRomDiff writes them), each run to its end in
// dampf's emulator and in dampfr-emu: clock, cycles, registers, interrupts and all of RAM must be the
// same. A program that starts the SPC700, which dampfr-emu does not have, counts as "sound" in both.
val dampfrEmuDiff = tasks.register("dampfrEmuDiff") {
    val javaSide = dampfrEmuDir.file("java-side/EmuState.java").asFile
    val roms = fileTree(layout.buildDirectory.dir("dampfrRomDiff")) { include("java-*/*.sfc"); exclude("**/*.linked.sfc") }
    group = "verification"
    description = "Runs dampf's ROMs of the exec tests in its emulator and in dampfr-emu and compares the state they end in"
    inputs.files(fileTree(dampfrEmuDir) { include("src/**", "Cargo.toml") }, dampfrWorkspace.file("Cargo.toml"), javaSide)
    inputs.files(roms)
    outputs.dir(layout.buildDirectory.dir("dampfrEmuDiff"))
    dependsOn(":dampf:compileJava", dampfrRomDiff, dampfrEmulatorBuild)
    onlyIf { cargoAvailable() }
    doLast {
        val out = layout.buildDirectory.dir("dampfrEmuDiff").get().asFile
        val cp = rootProject.file("compiler/dampf/build/classes/java/main").path
        fun lines(vararg command: String): List<String> {
            val process = ProcessBuilder(*command).redirectError(ProcessBuilder.Redirect.INHERIT).start()
            val lines = process.inputStream.bufferedReader().readLines()
            if (process.waitFor() != 0) throw GradleException("dampfrEmuDiff: ${command.take(5)} failed")
            return lines
        }
        val files = roms.files.map { it.path }.sorted().toTypedArray()
        lines("javac", "-cp", cp, "-d", out.path, javaSide.path)
        val dampf = lines("java", "-cp", "$out${File.pathSeparator}$cp", "EmuState", *files)
        val dampfr = lines(dampfrWorkspace.file("target/release/dampfr-emu").asFile.path, "state", *files)
        val wrong = dampf.zip(dampfr).filter { (a, b) -> a != b }
        println()
        println("dampfrEmuDiff: ${dampf.size - wrong.size} of ${files.size} ROMs end in the same state in both emulators")
        wrong.forEach { (a, b) -> println("    * dampf:    $a\n      dampfr-emu: $b") }
        if (files.isEmpty() || dampf.size != files.size || dampfr.size != files.size || wrong.isNotEmpty()) {
            throw GradleException("dampfrEmuDiff: not every ROM ends in the same state; see above")
        }
    }
}

// Wire all into `check` so a regression on a known-passing sample fails the build.
subprojects {
    plugins.withId("java") {
        tasks.named("check") {
            dependsOn(dampfrLirTextDiff)
            dependsOn(dampfrRomDiff)
            dependsOn(dampfrWeightsDiff)
            dependsOn(dampfrFrameLayoutDiff)
            dependsOn(dampfrTimingDiff)
            dependsOn(dampfrLirDiff)
            dependsOn(dampfrLirRawMirDiff)
            dependsOn(dampfrLirRunDiff)
            dependsOn(dampfrExamplesDiff)
            dependsOn(dampfrRefusedDiff)
            dependsOn(dampfrArgumentsDiff)
            dependsOn(dampfrEmuDiff)
        }
    }
}

// The reports on dampfr's code, for reading and not part of `check`, as dampf's are (-Pcoverage, cpd).

// dampfrCoverage: which lines of dampfr its unit tests and the programs of the tasks above run. The summary per
// file and the pages with every line are in build/reports/dampfrCoverage. Cargo builds it with counters in a
// target folder of its own, so target/release/dampfr stays as it is. The programs are the debug build's, which
// also checks every calculation for an overflow: a program in which dampfr panics is listed.
// (Three always are: `dampfr-mir run` stops at its limit where a program waits for an interrupt.)
// It needs llvm-profdata and llvm-cov: rustup's component llvm-tools, or the system's LLVM.
tasks.register("dampfrCoverage") {
    val examples = fileTree(layout.buildDirectory.dir("dampfrExamplesDiff/examples")) { include("*/*.args") }
    group = "verification"
    description = "Reports which lines of dampfr its unit tests and the programs of the dampfr...Diff tasks run"
    // these leave their programs in build/
    dependsOn(dampfrRomDiff, dampfrExamplesDiff, dampfrRefusedDiff, dampfrPreprocessDiff, dampfrTimingDiff)
    onlyIf { cargoAvailable() }
    doLast {
        fun output(vararg command: String): String {
            val process = ProcessBuilder(*command).directory(dampfrWorkspace.asFile).redirectError(ProcessBuilder.Redirect.INHERIT).start()
            return process.inputStream.bufferedReader().readText().also {
                if (process.waitFor() != 0) throw GradleException("dampfrCoverage: ${command.first()} failed; see above")
            }
        }
        val rust = output("rustc", "-vV").lines().associate { it.substringBefore(": ") to it.substringAfter(": ") }
        val rustTools = File(output("rustc", "--print", "sysroot").trim(), "lib/rustlib/${rust["host"]}/bin")
        val (profdata, cov) = listOf("llvm-profdata", "llvm-cov").map { tool ->
            (listOf(rustTools) + System.getenv("PATH").split(File.pathSeparator).map { File(it) })
                .map { it.resolve(tool) }.firstOrNull { it.canExecute() }?.path
                ?: throw GradleException("dampfrCoverage needs $tool of LLVM ${rust["LLVM version"]} or newer: " +
                    "`rustup component add llvm-tools`, or the system's package llvm")
        }

        val work = layout.buildDirectory.dir("dampfrCoverage").get().asFile
        val report = layout.buildDirectory.dir("reports/dampfrCoverage").get().asFile
        val (counts, programs) = listOf("counts", "programs").map { work.resolve(it) }
        listOf(counts, programs, report).forEach { it.deleteRecursively(); it.mkdirs() }
        // (%8m: the processes add their counts to eight files instead of writing one each)
        val environment = mapOf("RUSTFLAGS" to "-C instrument-coverage", "CARGO_TARGET_DIR" to work.resolve("target").path,
            "LLVM_PROFILE_FILE" to counts.resolve("%8m.profraw").path)

        // the unit tests; Cargo names their programs
        val log = work.resolve("cargo.txt")
        for (arguments in listOf(listOf("build", "--workspace"), listOf("test", "--workspace", "--lib", "--bins", "--tests"),
                listOf("test", "--workspace", "--lib", "--bins", "--tests", "--no-run", "--message-format=json"))) {
            if (cargo(log, *arguments.toTypedArray(), environment = environment) != 0) {
                log.readLines().forEach { println(it) }
                throw GradleException("dampfrCoverage: cargo ${arguments.first()} failed; see above")
            }
        }
        val testPrograms = log.readLines().mapNotNull { Regex("\"executable\":\"([^\"]+)\"").find(it)?.groupValues?.get(1) }
        val (dampfr, dump, mir, frontend, emulator) = listOf("dampfr", "dampfr-dump", "dampfr-mir", "dampfr-frontend", "dampfr-emu")
            .map { work.resolve("target/debug/$it").path }

        // the programs of the gates, each with the folder it runs in and the variables it gets
        class Call(val command: List<String>, val folder: File = projectDir, val variables: Map<String, String> = mapOf())
        val kit = file("lib/include").path
        val headers = file("compiler/dampf/src/main/resources/dampf/include").path
        val calls = mutableListOf<Call>()
        fun build(arguments: List<String>, folder: File = projectDir, variables: Map<String, String> = mapOf()) {
            val rom = programs.resolve("${calls.size}").also { it.mkdirs() }.resolve("out.sfc").path
            calls += Call(listOf(dampfr) + arguments + listOf("-o", rom), folder, variables)
        }
        val execTests = execDir.listFiles { f -> f.name.endsWith(".c") }!!.map { it.path }
        val fixtures = fileTree(dampfrCodegenFixturesDir) { include("*.c", "rom/*.c", "interrupts/*.c") }.map { it.path }
        for (c in execTests + fixtures) {
            build(listOf("compile", "-I", kit, c, "--entry", "test_main"))
            calls += listOf(listOf("lir-dump"), listOf("lir-dump", "--raw-mir")).map {
                Call(listOf(dump) + it.take(1) + listOf("--headers-dir", headers, "-I", kit) + it.drop(1) + c) }
        }
        for (c in execTests) {
            calls += listOf("weights", "frame-layout").map { Call(listOf(dump, it, "-I", kit, c)) }
            calls += listOf("mir", "run", "mir-opt", "ranges").map { Call(listOf(mir, it, "-I", kit, c)) }
            calls += Call(listOf(frontend, "ast-dump", "-I", kit, c))
        }
        dampfrCodegenSamplesDir.listFiles { f -> f.name.endsWith(".s") }!!.forEach { calls += Call(listOf(dump, "lir-text", it.path)) }
        fileTree(layout.buildDirectory.dir("dampfrTimingDiff")) { include("*.bundle.txt") }.forEach { calls += Call(listOf(dump, "timing", it.path)) }
        examples.forEach { build(listOf("build", "@${it.path}")) }
        fun index(path: String) = layout.buildDirectory.file(path).get().asFile.readLines().map { it.split('\t').drop(2) }
        index("dampfrRefusedDiff/cases/index.txt").forEach { build(listOf("build", "-I", kit, "--headers-dir", headers, "--entry", "test_main") + it) }
        index("dampfrPreprocessDiff/results/index.txt").forEach { calls += Call(listOf(frontend, "preprocess", "--headers-dir", headers) + it) }
        val cases = dampfrCodegenFixturesDir.resolve("arguments/cases.txt")
        for (case in cases.readLines().filter { it.isNotBlank() && !it.startsWith("#") }) {
            val (variables, arguments) = case.split(" ").partition { it.matches(Regex("[A-Z_]+=.*")) }
            build(listOf("build", "-I", kit, "--entry", "test_main") + arguments, cases.parentFile,
                variables.associate { it.substringBefore("=") to it.substringAfter("=") })
        }
        fileTree(layout.buildDirectory.dir("dampfrRomDiff")) { include("java-*/*.s") }.groupBy { it.parentFile }.values
            .forEach { modules -> build(listOf("link") + modules.map { it.path }) }
        fileTree(layout.buildDirectory.dir("dampfrRomDiff")) { include("java-*/*.sfc"); exclude("**/*.linked.sfc") }
            .forEach { calls += Call(listOf(emulator, "state", it.path)) }

        val workers = java.util.concurrent.Executors.newFixedThreadPool(Runtime.getRuntime().availableProcessors())
        val panics = calls.map { call -> workers.submit(java.util.concurrent.Callable {
            val error = File.createTempFile("error", ".txt", programs)
            val process = ProcessBuilder(call.command).directory(call.folder)
                .redirectOutput(ProcessBuilder.Redirect.DISCARD).redirectError(error)
            process.environment() += environment + call.variables
            process.start().waitFor()
            // (not by the exit code: dampfr catches some panics and goes on)
            val lines = error.readLines()
            lines.indexOfFirst { "panicked at" in it }.takeIf { it >= 0 }
                ?.let { call.command.joinToString(" ") + "\n      " + lines.drop(it).take(2).joinToString(" ") }
        }) }.mapNotNull { it.get() }
        workers.shutdown()

        val data = work.resolve("all.profdata").path
        output(profdata, "merge", "-sparse", "-o", data, *counts.listFiles()!!.map { it.path }.toTypedArray())
        val objects = (testPrograms + listOf(dump, mir, frontend, emulator)).distinct().filter { it != dampfr }.flatMap { listOf("-object", it) }
        val arguments = arrayOf(dampfr, *objects.toTypedArray(), "-instr-profile=$data",
            "-ignore-filename-regex=/tests/|/tests\\.rs$|/rustc/|/\\.cargo/")
        val summary = report.resolve("summary.txt")
        summary.writeText(output(cov, "report", *arguments))
        output(cov, "show", *arguments, "-format=html", "-output-dir=${report.resolve("html")}")
        println()
        println("dampfrCoverage: the unit tests and ${calls.size} calls of the gates' programs")
        summary.readLines().filter { it.startsWith("Filename") || it.startsWith("TOTAL") }.forEach { println("  $it") }
        println("  $summary\n  ${report.resolve("html/index.html")}")
        if (panics.isNotEmpty()) {
            println("  with a panic (${panics.size}):")
            panics.forEach { println("    * $it") }
        }
    }
}

// dampfrCpd: copied code in dampfr (PMD's CPD, as `cpd` for dampf): build/reports/dampfrCpd/main.txt.
// -PcpdTokens=<N> sets the smallest duplicate reported (default 100 tokens). PMD cannot read every file
// of Rust; the report ends with the ones it left out.
val dampfrCpdTool = configurations.create("dampfrCpdTool")
dependencies { dampfrCpdTool("net.sourceforge.pmd:pmd-cli:7.29.0"); dampfrCpdTool("net.sourceforge.pmd:pmd-rust:7.29.0") }

tasks.register<JavaExec>("dampfrCpd") {
    group = "verification"
    description = "Finds copied code in dampfr with PMD's CPD"
    classpath = dampfrCpdTool
    mainClass = "net.sourceforge.pmd.cli.PmdCli"
    val report = layout.buildDirectory.file("reports/dampfrCpd/main.txt").get().asFile
    val sources = listOf("frontend", "mir", "codegen", "emu").map { dampfrWorkspace.dir("$it/src").asFile }
    val tokens = providers.gradleProperty("cpdTokens").getOrElse("100")
    inputs.files(sources.map { fileTree(it) })
    inputs.property("tokens", tokens)
    outputs.file(report)
    args("cpd", "--language", "rust", "--minimum-tokens", tokens, "--format", "text", "--report-file", report.path,
        "--no-fail-on-violation", "--no-fail-on-error")
    sources.forEach { args("--dir", it.path) }
    val errors = ByteArrayOutputStream()
    errorOutput = errors
    doFirst { report.parentFile.mkdirs() }
    doLast {
        val (skipped, others) = errors.toString(Charsets.UTF_8).lines().filter { it.isNotBlank() }.partition { "Skipping file" in it }
        others.forEach { println(it) }
        val left = "Left out, because PMD cannot read them: ${skipped.size}\n" +
            skipped.joinToString("") { "  " + it.substringAfter("Skipping file: ") + "\n" }
        report.appendText("=====================================================================\n$left")
        println("CPD report: $report, ${report.readLines().count { it.startsWith("Found a ") }} copies of $tokens tokens or more")
        print(left)
    }
}
