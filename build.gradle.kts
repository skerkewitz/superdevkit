import java.io.ByteArrayOutputStream

// The version of the whole kit (ADR-6F3CJT1P): milestone N is 0.N.0. dampf --version and
// superdevkit --version print it. `./gradlew installDist` writes the distribution in the shape of a
// release (ADR-6F60Z9QJ) to build/install/superdevkit: bin/ (dampf, superdevkit), java/, include/.
// `./gradlew releaseZip` adds the Java runtime and raylib and writes the zip of this system.
allprojects {
    group = "superdevkit"
    version = "0.12.0"
    repositories {
        mavenCentral()
    }
}

// rust-emu/: the Rust port of dampf's SNES emulator (Track B). The task shells out to `cargo`
// and skips cleanly when the toolchain is not installed, so Java-only builds stay green. Not yet
// wired into `check`: a later slice adds the cycle-match diff against the Java emulator and
// hooks that into `check` (see rust-emu/README.md).
val rustEmuDir = layout.projectDirectory.dir("rust-emu")

fun cargoAvailable(): Boolean =
    providers.exec {
        commandLine("cargo", "--version")
        isIgnoreExitValue = true
    }.result.get().exitValue == 0

val rustEmulatorBuild = tasks.register<Exec>("rustEmulatorBuild") {
    group = "verification"
    description = "Builds the Rust SNES emulator port (cargo build --release)."
    workingDir = rustEmuDir.asFile
    commandLine("cargo", "build", "--release")
    onlyIf { cargoAvailable() }
}

tasks.register<Exec>("rustEmulatorTest") {
    group = "verification"
    description = "Tests the Rust SNES emulator port (cargo test)."
    workingDir = rustEmuDir.asFile
    commandLine("cargo", "test")
    onlyIf { cargoAvailable() }
    dependsOn(rustEmulatorBuild)
}

// rust-mir/: the Rust port of dampf's MIR text printer and interpreter (Track C). Two diff
// harnesses cross-check the Rust implementation against Java on every exec test — `rustMirTextDiff`
// compares the MIR text (`dampf.tools.Mir` vs `rust-mir mir`), `rustMirRunDiff` compares the
// final globals after the interpreter runs (`MirRunner`-shape vs `rust-mir run`). Both are gated
// on `rust-mir/known-passing.txt` so a listed test must match or the task fails, while a test
// not yet listed is reported informationally. Skipped on machines without Rust so Java-only
// builds stay green.
val rustMirDir = layout.projectDirectory.dir("rust-mir")
val execDir = file("compiler/src/test/resources/exec")

fun registerRustMirDiff(
    taskName: String,
    rustSubcommand: String,
    javaDriver: String,
    outputDirName: String,
    descriptionText: String,
) = tasks.register(taskName) {
    group = "verification"
    description = descriptionText
    val knownPassingFile = rustMirDir.file("known-passing.txt").asFile
    val classpathRoots = listOf(
        rootProject.file("compiler/build/classes/java/main"),
        rootProject.file("compiler/build/resources/main"),
    )
    inputs.dir(rustMirDir.dir("src"))
    inputs.file(rustMirDir.file("Cargo.toml"))
    inputs.dir(rootProject.file("rust/src"))
    inputs.file(rootProject.file("rust/Cargo.toml"))
    inputs.file(rustMirDir.file("java-side/$javaDriver.java"))
    inputs.file(knownPassingFile)
    inputs.files(execDir.listFiles { f -> f.name.endsWith(".c") })
    outputs.dir(layout.buildDirectory.dir(outputDirName))
    dependsOn(":compiler:compileJava", ":compiler:processResources")
    onlyIf { cargoAvailable() }
    doLast {
        val rustMirDirFile = rustMirDir.asFile
        val cargoStatus = ProcessBuilder("cargo", "build", "--release")
            .directory(rustMirDirFile).inheritIO().start().waitFor()
        if (cargoStatus != 0) {
            throw GradleException("cargo build --release failed (exit $cargoStatus)")
        }
        val rustBin = rustMirDirFile.resolve("target/release/rust-mir")
        if (!rustBin.canExecute()) {
            throw GradleException("rust binary not found at $rustBin")
        }

        val gradleCaches = file(System.getProperty("user.home")).resolve(".gradle/caches")
        val antlr = fileTree(gradleCaches) { include("**/antlr4-runtime-*.jar") }.files.firstOrNull()
            ?: throw GradleException("antlr4-runtime jar not in ~/.gradle/caches")
        val cp = (classpathRoots + antlr).joinToString(File.pathSeparator) { it.absolutePath }

        val javaSideDir = rustMirDirFile.resolve("java-side")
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

        for (c in tests) {
            val name = c.nameWithoutExtension
            val rustOut = outDir.resolve("$name.rust.txt")
            val javaOut = outDir.resolve("$name.java.txt")

            fun run(cmd: List<String>, out: java.io.File): Pair<Int, String> {
                val err = ByteArrayOutputStream()
                val p = ProcessBuilder(cmd).redirectErrorStream(false).redirectOutput(out).start()
                p.errorStream.copyTo(err)
                return p.waitFor() to err.toString(Charsets.UTF_8)
            }

            val (rc, rerr) = run(listOf(rustBin.absolutePath, rustSubcommand, c.absolutePath), rustOut)
            val (jc, jerr) = run(
                listOf("java", "-cp", "${javaSideDir.absolutePath}${File.pathSeparator}$cp", javaDriver, c.absolutePath, rootProject.file("lib/include").absolutePath),
                javaOut,
            )

            when {
                // Both sides skip (exit 2): this test is outside the current slice; silently skip.
                rc == 2 && jc == 2 -> skipped += name
                // Java skipped, Rust didn't — a divergence worth flagging.
                rc == 0 && jc == 2 -> {
                    val msg = "java skipped, rust produced output; java stderr: ${jerr.lines().firstOrNull()?.take(200) ?: ""}"
                    if (name in known) failedKnown += name to msg else failedOther += name to msg
                }
                // Hard failure on either side.
                rc != 0 && rc != 2 -> {
                    val msg = "rust-mir exit $rc: ${rerr.lines().firstOrNull()?.take(200) ?: ""}"
                    if (name in known) failedKnown += name to msg else failedOther += name to msg
                }
                jc != 0 && jc != 2 -> {
                    val msg = "$javaDriver exit $jc: ${jerr.lines().firstOrNull()?.take(200) ?: ""}"
                    if (name in known) failedKnown += name to msg else failedOther += name to msg
                }
                // Rust skipped, Java didn't — expected while the Rust port is growing.
                rc == 2 && jc == 0 -> {
                    skipped += name
                    if (name in known) {
                        val msg = "rust skipped: ${rerr.lines().firstOrNull()?.take(200) ?: ""}"
                        failedKnown += name to msg
                    }
                }
                // Both ran to completion — compare byte-for-byte.
                rc == 0 && jc == 0 -> {
                    if (rustOut.readBytes().contentEquals(javaOut.readBytes())) {
                        passed += name
                        if (name !in known) newlyPassing += name
                    } else {
                        val diff = ProcessBuilder("diff", "-u", javaOut.absolutePath, rustOut.absolutePath)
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

val rustMirTextDiff = registerRustMirDiff(
    taskName = "rustMirTextDiff",
    rustSubcommand = "mir",
    javaDriver = "MirText",
    outputDirName = "rustMirTextDiff",
    descriptionText = "Diffs rust-mir's MIR text against dampf.mir.Printer on every exec test",
)

val rustMirRunDiff = registerRustMirDiff(
    taskName = "rustMirRunDiff",
    rustSubcommand = "run",
    javaDriver = "MirGlobals",
    outputDirName = "rustMirRunDiff",
    descriptionText = "Diffs rust-mir's final globals against dampf's MIR interpreter on every exec test",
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
            dependsOn(rustMirTextDiff)
            dependsOn(rustMirRunDiff)
        }
    }
}

// Rust-frontend diff harness: compiles the Rust port of dampf's frontend (rust/), compiles the
// standalone Java AST-dump helper (rust/java-side/AstDump.java — not part of dampf.Main), and for
// every .c in compiler/src/test/resources/exec/ compares the two dumps byte-for-byte. A test
// listed in rust/known-passing.txt must match or the task fails; a test not in that list is
// reported but does not fail. Lets coverage grow without breaking CI.
tasks.register("rustFrontendDiff") {
    group = "verification"
    description = "Diffs dampf-rs' typed AST against Java dampf's on every exec test"
    val execDir = rootProject.file("compiler/src/test/resources/exec")
    val rustDir = rootProject.file("rust")
    val knownPassingFile = rustDir.resolve("known-passing.txt")
    val classpathRoots = listOf(
        rootProject.file("compiler/build/classes/java/main"),
        rootProject.file("compiler/build/resources/main"),
    )
    inputs.dir(rustDir.resolve("src"))
    inputs.file(rustDir.resolve("Cargo.toml"))
    inputs.file(rustDir.resolve("java-side/AstDump.java"))
    inputs.file(knownPassingFile)
    inputs.files(execDir.listFiles { f -> f.name.endsWith(".c") })
    outputs.dir(layout.buildDirectory.dir("rustFrontendDiff"))
    dependsOn(":compiler:compileJava", ":compiler:processResources")
    doLast {
        // 1. cargo build --release
        rustDir.resolve("target/release").mkdirs()
        val cargoStatus = ProcessBuilder("cargo", "build", "--release")
            .directory(rustDir).inheritIO().start().waitFor()
        if (cargoStatus != 0) {
            throw GradleException("cargo build --release failed (exit $cargoStatus)")
        }
        val rustBin = rustDir.resolve("target/release/dampf-rs")
        if (!rustBin.canExecute()) {
            throw GradleException("rust binary not found at $rustBin")
        }

        // 2. Find antlr4-runtime jar from the Gradle cache (same place run.sh uses).
        val gradleCaches = file(System.getProperty("user.home")).resolve(".gradle/caches")
        val antlr = fileTree(gradleCaches) { include("**/antlr4-runtime-*.jar") }.files.firstOrNull()
            ?: throw GradleException("antlr4-runtime jar not in ~/.gradle/caches")
        val cp = (classpathRoots + antlr).joinToString(File.pathSeparator) { it.absolutePath }

        // 3. Compile the Java helper once.
        val javaSideDir = rustDir.resolve("java-side")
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
        val outDir = layout.buildDirectory.dir("rustFrontendDiff").get().asFile
        outDir.mkdirs()

        val passed = mutableListOf<String>()
        val failedKnown = mutableListOf<Pair<String, String>>()
        val failedOther = mutableListOf<Pair<String, String>>()
        val newlyPassing = mutableListOf<String>()

        for (c in tests) {
            val name = c.nameWithoutExtension
            val rustOut = outDir.resolve("$name.rust.txt")
            val javaOut = outDir.resolve("$name.java.txt")

            fun capture(cmd: List<String>): Pair<Int, String> {
                val err = ByteArrayOutputStream()
                val p = ProcessBuilder(cmd).redirectErrorStream(false).redirectOutput(rustOut).start()
                p.errorStream.copyTo(err)
                return p.waitFor() to err.toString(Charsets.UTF_8)
            }

            val (rc, rerr) = capture(listOf(rustBin.absolutePath, "ast-dump", c.absolutePath))
            if (rc != 0) {
                val msg = "dampf-rs exit $rc: ${rerr.lines().firstOrNull()?.take(200) ?: ""}"
                if (name in known) failedKnown += name to msg else failedOther += name to msg
                continue
            }

            val javaErr = ByteArrayOutputStream()
            val jp = ProcessBuilder("java", "-cp", "${javaSideDir.absolutePath}${File.pathSeparator}$cp", "AstDump", c.absolutePath)
                .redirectErrorStream(false).redirectOutput(javaOut).start()
            jp.errorStream.copyTo(javaErr)
            val jrc = jp.waitFor()
            if (jrc != 0) {
                val msg = "java AstDump exit $jrc: ${javaErr.toString(Charsets.UTF_8).lines().firstOrNull()?.take(200) ?: ""}"
                if (name in known) failedKnown += name to msg else failedOther += name to msg
                continue
            }

            val rustBytes = rustOut.readBytes()
            val javaBytes = javaOut.readBytes()
            if (rustBytes.contentEquals(javaBytes)) {
                passed += name
                if (name !in known) newlyPassing += name
            } else {
                val diffErr = ByteArrayOutputStream()
                val d = ProcessBuilder("diff", "-u", javaOut.absolutePath, rustOut.absolutePath)
                    .redirectOutput(outDir.resolve("$name.diff.txt")).redirectErrorStream(true).start()
                d.errorStream.copyTo(diffErr); d.waitFor()
                val msg = "ast-dump mismatch (see build/rustFrontendDiff/$name.diff.txt)"
                if (name in known) failedKnown += name to msg else failedOther += name to msg
            }
        }

        // 5. Report.
        println()
        println("rustFrontendDiff: ${passed.size} of ${tests.size} tests match byte-for-byte.")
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
            throw GradleException("rustFrontendDiff: ${failedKnown.size} regression(s) in known-passing tests")
        }
        val missing = known - passed.toSet()
        if (missing.isNotEmpty()) {
            throw GradleException("rustFrontendDiff: known-passing tests not found or skipped: ${missing.sorted()}")
        }
    }
}

// Wire the diff harness into `check` (and therefore `build`) so a regression in the Rust port
// fails CI, while tests not yet in known-passing.txt only inform.
subprojects {
    plugins.withId("java") {
        tasks.named("check") { dependsOn(rootProject.tasks.named("rustFrontendDiff")) }
    }
}

// rust-codegen/: the Rust port of dampf's LIR, 65816 codegen and SNES ROM builder (Track D).
// Slice-1 ships the LIR data model, a byte-identical LPrinter and LParser, and a round-trip
// diff harness on hand-crafted samples. MIR→LIR selection, dampf's assembler/linker and
// RomBuilder are deferred: the rustRomDiff task is wired with the same shape but with an
// empty known-passing set, so slice-2+ only has to flip the gate. See rust-codegen/JOURNAL.md.
val rustCodegenDir = layout.projectDirectory.dir("rust-codegen")
val rustCodegenSamplesDir = rustCodegenDir.dir("samples").asFile
val rustCodegenKnownPassing = rustCodegenDir.file("known-passing.txt").asFile

val rustLirTextDiff = tasks.register("rustLirTextDiff") {
    group = "verification"
    description = "Diffs rust-codegen's LIR parse+print round-trip against dampf.lir.LParser/LPrinter on every hand-crafted sample"
    val classpathRoots = listOf(
        rootProject.file("compiler/build/classes/java/main"),
        rootProject.file("compiler/build/resources/main"),
    )
    inputs.dir(rustCodegenDir.dir("src"))
    inputs.file(rustCodegenDir.file("Cargo.toml"))
    inputs.file(rustCodegenDir.file("java-side/LirRoundtrip.java"))
    inputs.file(rustCodegenKnownPassing)
    inputs.files(rustCodegenSamplesDir.listFiles { f -> f.name.endsWith(".s") } ?: emptyArray<File>())
    outputs.dir(layout.buildDirectory.dir("rustLirTextDiff"))
    dependsOn(":compiler:compileJava", ":compiler:processResources")
    onlyIf { cargoAvailable() }
    doLast {
        val rustCodegenDirFile = rustCodegenDir.asFile
        val cargoStatus = ProcessBuilder("cargo", "build", "--release")
            .directory(rustCodegenDirFile).inheritIO().start().waitFor()
        if (cargoStatus != 0) {
            throw GradleException("cargo build --release failed (exit $cargoStatus)")
        }
        val rustBin = rustCodegenDirFile.resolve("target/release/rust-codegen")
        if (!rustBin.canExecute()) {
            throw GradleException("rust binary not found at $rustBin")
        }

        val gradleCaches = file(System.getProperty("user.home")).resolve(".gradle/caches")
        val antlr = fileTree(gradleCaches) { include("**/antlr4-runtime-*.jar") }.files.firstOrNull()
            ?: throw GradleException("antlr4-runtime jar not in ~/.gradle/caches")
        val cp = (classpathRoots + antlr).joinToString(File.pathSeparator) { it.absolutePath }

        val javaSideDir = rustCodegenDirFile.resolve("java-side")
        val javaSideClass = javaSideDir.resolve("LirRoundtrip.class")
        val javaSideSrc = javaSideDir.resolve("LirRoundtrip.java")
        if (!javaSideClass.exists() || javaSideClass.lastModified() < javaSideSrc.lastModified()) {
            val javacStatus = ProcessBuilder("javac", "-cp", cp, "-d", javaSideDir.absolutePath, javaSideSrc.absolutePath)
                .inheritIO().start().waitFor()
            if (javacStatus != 0) {
                throw GradleException("javac on LirRoundtrip.java failed (exit $javacStatus)")
            }
        }

        val known = rustCodegenKnownPassing.readLines().map { it.trim() }.filter { it.isNotBlank() && !it.startsWith("#") }.toSet()
        val samples = (rustCodegenSamplesDir.listFiles { f -> f.name.endsWith(".s") } ?: emptyArray()).sortedBy { it.name }
        val outDir = layout.buildDirectory.dir("rustLirTextDiff").get().asFile
        outDir.mkdirs()

        val passed = mutableListOf<String>()
        val failedKnown = mutableListOf<Pair<String, String>>()
        val failedOther = mutableListOf<Pair<String, String>>()
        val newlyPassing = mutableListOf<String>()

        for (s in samples) {
            val name = s.nameWithoutExtension
            val rustOut = outDir.resolve("$name.rust.txt")
            val javaOut = outDir.resolve("$name.java.txt")

            fun run(cmd: List<String>, out: java.io.File): Pair<Int, String> {
                val err = ByteArrayOutputStream()
                val p = ProcessBuilder(cmd).redirectErrorStream(false).redirectOutput(out).start()
                p.errorStream.copyTo(err)
                return p.waitFor() to err.toString(Charsets.UTF_8)
            }

            val (rc, rerr) = run(listOf(rustBin.absolutePath, "lir-text", s.absolutePath), rustOut)
            val (jc, jerr) = run(
                listOf("java", "-cp", "${javaSideDir.absolutePath}${File.pathSeparator}$cp", "LirRoundtrip", s.absolutePath),
                javaOut,
            )
            when {
                rc != 0 -> {
                    val msg = "rust-codegen exit $rc: ${rerr.lines().firstOrNull()?.take(200) ?: ""}"
                    if (name in known) failedKnown += name to msg else failedOther += name to msg
                }
                jc != 0 -> {
                    val msg = "LirRoundtrip exit $jc: ${jerr.lines().firstOrNull()?.take(200) ?: ""}"
                    if (name in known) failedKnown += name to msg else failedOther += name to msg
                }
                else -> {
                    if (rustOut.readBytes().contentEquals(javaOut.readBytes())) {
                        passed += name
                        if (name !in known) newlyPassing += name
                    } else {
                        val diff = ProcessBuilder("diff", "-u", javaOut.absolutePath, rustOut.absolutePath)
                            .redirectOutput(outDir.resolve("$name.diff.txt")).redirectErrorStream(true).start()
                        diff.waitFor()
                        val msg = "mismatch (see build/rustLirTextDiff/$name.diff.txt)"
                        if (name in known) failedKnown += name to msg else failedOther += name to msg
                    }
                }
            }
        }

        println()
        println("rustLirTextDiff: ${passed.size} of ${samples.size} samples match byte-for-byte.")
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
            throw GradleException("rustLirTextDiff: ${failedKnown.size} regression(s) in known-passing samples")
        }
        val missing = known - passed.toSet()
        if (missing.isNotEmpty()) {
            throw GradleException("rustLirTextDiff: known-passing samples not found or passed: ${missing.sorted()}")
        }
    }
}

// rustRomDiff: slice-1 placeholder. Iterates over the exec corpus and calls `rust-codegen rom
// <file.c>` which exits 2 in slice-1 (no MIR→LIR selection, no RomBuilder). known-passing has
// no entries that match an exec test, so the task passes on every slice-1 run; slice-2+ ports
// the backend and starts adding entries.
val rustRomDiff = tasks.register("rustRomDiff") {
    group = "verification"
    description = "Diffs rust-codegen's .sfc against dampf's on every exec test (slice-1 placeholder: both sides skip)"
    inputs.dir(rustCodegenDir.dir("src"))
    inputs.file(rustCodegenDir.file("Cargo.toml"))
    inputs.file(rustCodegenKnownPassing)
    inputs.files(execDir.listFiles { f -> f.name.endsWith(".c") })
    outputs.dir(layout.buildDirectory.dir("rustRomDiff"))
    dependsOn(":compiler:compileJava", ":compiler:processResources")
    onlyIf { cargoAvailable() }
    doLast {
        val rustCodegenDirFile = rustCodegenDir.asFile
        val cargoStatus = ProcessBuilder("cargo", "build", "--release")
            .directory(rustCodegenDirFile).inheritIO().start().waitFor()
        if (cargoStatus != 0) {
            throw GradleException("cargo build --release failed (exit $cargoStatus)")
        }
        val rustBin = rustCodegenDirFile.resolve("target/release/rust-codegen")
        if (!rustBin.canExecute()) {
            throw GradleException("rust binary not found at $rustBin")
        }

        val allKnown = rustCodegenKnownPassing.readLines().map { it.trim() }.filter { it.isNotBlank() && !it.startsWith("#") }.toSet()
        val tests = execDir.listFiles { f -> f.name.endsWith(".c") }!!.sortedBy { it.name }
        // Only entries whose names correspond to an exec test name are the rustRomDiff gate;
        // the rest of the file is for rustLirTextDiff (hand-crafted LIR samples), which has a
        // disjoint name space.
        val testNames = tests.map { it.nameWithoutExtension }.toSet()
        val known = allKnown.filter { it in testNames }.toSet()
        val outDir = layout.buildDirectory.dir("rustRomDiff").get().asFile
        outDir.mkdirs()

        val skipped = mutableListOf<String>()
        val failedKnown = mutableListOf<Pair<String, String>>()

        for (c in tests) {
            val name = c.nameWithoutExtension
            val rustOut = outDir.resolve("$name.rust.sfc")
            val err = ByteArrayOutputStream()
            val p = ProcessBuilder(rustBin.absolutePath, "rom", c.absolutePath)
                .redirectErrorStream(false).redirectOutput(rustOut).start()
            p.errorStream.copyTo(err)
            val rc = p.waitFor()
            when {
                rc == 2 -> skipped += name
                rc != 0 -> {
                    val msg = "rust-codegen exit $rc: ${err.toString(Charsets.UTF_8).lines().firstOrNull()?.take(200) ?: ""}"
                    if (name in known) failedKnown += name to msg
                }
                else -> {
                    // rust-codegen produced a ROM. The Java-side .sfc comparison lands in slice-2+;
                    // for now, report it so a listed test in known-passing.txt is expected to pass.
                    if (name in known) {
                        failedKnown += name to "slice-1 rustRomDiff does not compare .sfc bytes yet; remove from known-passing.txt"
                    }
                }
            }
        }

        println()
        println("rustRomDiff: ${tests.size} exec tests scanned, ${skipped.size} skipped (slice-1: rust-codegen rom is unimplemented).")
        println("  known-passing (must stay green): 0 of ${known.size}")
        if (failedKnown.isNotEmpty()) {
            println()
            println("REGRESSED known-passing tests (${failedKnown.size}):")
            failedKnown.sortedBy { it.first }.forEach { (n, m) -> println("    * $n  $m") }
            throw GradleException("rustRomDiff: ${failedKnown.size} regression(s) in known-passing tests")
        }
    }
}

// Wire both into `check` so a regression on a known-passing LIR sample fails the build.
subprojects {
    plugins.withId("java") {
        tasks.named("check") {
            dependsOn(rustLirTextDiff)
            dependsOn(rustRomDiff)
        }
    }
}
