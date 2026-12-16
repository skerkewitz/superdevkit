import java.io.ByteArrayOutputStream

// dampfr, the Rust compiler (compiler/dampfr, ADR-6H7WYDFK), in Gradle: its unit tests and clippy, the tasks
// dampfr...Diff, which compare it with dampf, and two reports on its code. The root build file applies this
// one, so paths here start at the repository's top. compiler/dampfr/codegen/README.md says what each task is for.
//
// Every task is skipped on a machine without Rust, so that the Java side builds there.

val dampfrWorkspace = layout.projectDirectory.dir("compiler/dampfr")
val frontendDir = dampfrWorkspace.dir("frontend").asFile
val codegenDir = dampfrWorkspace.dir("codegen").asFile
val fixtures = codegenDir.resolve("fixtures")
val dampfDir = file("compiler/dampf")
val dampfHeaders = dampfDir.resolve("src/main/resources/dampf/include")
val kitInclude = file("lib/include")

// the C files most gates go through: the execution tests of dampf, and some that only dampfr's gates have
val execDir = dampfDir.resolve("src/test/resources/exec")
val execTests = fileTree(execDir) { include("*.c") }
val execAssembly = fileTree(execDir) { include("asm/*.s") }   // (DAMPF_ASM)

// ---- what the tasks share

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

// Cargo in dampfr's workspace, all it prints in a file: its exit code
fun cargo(log: File, vararg arguments: String, environment: Map<String, String> = mapOf()): Int {
    log.parentFile.mkdirs()
    val process = ProcessBuilder("cargo", *arguments).directory(dampfrWorkspace.asFile)
        .redirectErrorStream(true).redirectOutput(log)
    process.environment() += environment + ("CARGO_TERM_COLOR" to "never")
    return process.start().waitFor()
}

// what a program prints, run in dampfr's workspace; that it fails is an error of the task
fun printed(task: String, vararg command: String): String {
    val process = ProcessBuilder(*command).directory(dampfrWorkspace.asFile).redirectError(ProcessBuilder.Redirect.INHERIT).start()
    return process.inputStream.bufferedReader().readText().also {
        if (process.waitFor() != 0) throw GradleException("$task: ${command.first()} failed; see above")
    }
}

// llvm-profdata and llvm-cov, which read what a build with `-C instrument-coverage` counted: those of rustup's
// component llvm-tools for the Rust that Cargo uses here, else the system's on PATH (they must be of an LLVM as
// new as Rust's); null without them
fun llvmTools(): Pair<String, String>? {
    fun said(vararg command: String) = runCatching {
        ProcessBuilder(*command).directory(dampfrWorkspace.asFile).start().inputStream.bufferedReader().readText()
    }.getOrDefault("")
    val host = said("rustc", "-vV").lines().firstOrNull { it.startsWith("host: ") }?.removePrefix("host: ")
    val rustTools = File(said("rustc", "--print", "sysroot").trim(), "lib/rustlib/$host/bin")
    val (profdata, cov) = listOf("llvm-profdata", "llvm-cov").map { tool ->
        (listOf(rustTools) + System.getenv("PATH").split(File.pathSeparator).map { File(it) })
            .map { it.resolve(tool) }.firstOrNull { it.canExecute() }?.path
    }
    return if (profdata != null && cov != null) profdata to cov else null
}
val llvmToolsHint = "`rustup component add llvm-tools` in compiler/dampfr, or the system's package llvm"

// all that the unit tests and clippy read: the workspace, and what it includes or opens of dampf
fun dampfrSources() = files(
    fileTree(dampfrWorkspace) { exclude("target/**", "**/*.class", "**/*.md") },
    dampfDir.resolve("src/main/resources"), execDir)

// the version of the Rust that Cargo uses here, "" without one
val rustVersion = provider {
    runCatching {
        ProcessBuilder("rustc", "--version").directory(dampfrWorkspace.asFile).start()
            .inputStream.bufferedReader().readText().split(" ")[1]
    }.getOrDefault("")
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

// dampfr's programs, which all gates run: dampfr, dampfr-dump, dampfr-mir, dampfr-frontend and dampfr-emu.
// (Cargo knows what has to be built again.)
val dampfrBuild = tasks.register("dampfrBuild") {
    group = "build"
    description = "Builds dampfr's programs (cargo build --release)"
    onlyIf { cargoAvailable() }
    doLast {
        val log = layout.buildDirectory.file("dampfrBuild/output.txt").get().asFile
        if (cargo(log, "build", "--release", "--workspace") != 0) {
            log.readLines().forEach { println(it) }
            throw GradleException("dampfrBuild: cargo build --release failed; see above")
        }
    }
}

fun dampfrProgram(name: String) = dampfrWorkspace.file("target/release/$name").asFile.path

// the libraries dampf needs to run (ANTLR's runtime)
val dampfDependencies = configurations.create("dampfDependencies") {
    attributes { attribute(Usage.USAGE_ATTRIBUTE, objects.named(Usage.JAVA_RUNTIME)) }
}
dependencies { dampfDependencies(project(":dampf")) }
val dampfLibraries = dampfDependencies.incoming.artifactView { componentFilter { it is ModuleComponentIdentifier } }.files

// dampf as the build compiled it; with the kit's command, and with the classes of dampf's tests
val dampfClasses = files(dampfDir.resolve("build/classes/java/main"), dampfDir.resolve("build/resources/main"))
val cliClasses = files("cli/build/classes/java/main", "cli/build/resources/main")
val dampfTestClasses = files(dampfDir.resolve("build/classes/java/test"))

fun classPath(vararg parts: FileCollection) = files(*parts, dampfLibraries).files.joinToString(File.pathSeparator) { it.path }

/**
 * A task that compares the two compilers. It runs again when one of them changed: all crates of dampfr and the
 * compiled dampf are its inputs, the rest the task names itself. Its results are in build/<name>.
 */
fun gate(name: String, about: String, configure: Task.() -> Unit) = tasks.register(name) {
    group = "verification"
    description = about
    inputs.files(fileTree(dampfrWorkspace) { include("*/src/**", "*/Cargo.toml", "Cargo.toml", "Cargo.lock") })
    inputs.property("rust", rustVersion)
    inputs.files(dampfClasses, dampfLibraries)
    outputs.dir(layout.buildDirectory.dir(name))
    dependsOn(dampfrBuild, ":dampf:classes")
    onlyIf { cargoAvailable() }
    configure()
}

/** The folder of a gate's results, emptied. */
fun Task.emptyResults(): File = resultsOf(name).also {
    it.deleteRecursively()
    it.mkdirs()
}

fun resultsOf(gate: String): File = layout.buildDirectory.dir(gate).get().asFile

/** Runs a command of a gate and prints what it prints; the gate fails with it. */
fun Task.run(problem: String, vararg command: String) {
    // (through println: the daemon's own standard output does not reach the console)
    val process = ProcessBuilder(*command).directory(projectDir).redirectErrorStream(true).start()
    process.inputStream.bufferedReader().forEachLine { println(it) }
    val exit = process.waitFor()
    if (exit != 0) {
        throw GradleException("$name: $problem (exit $exit)")
    }
}

/** Compiles a gate's own Java; the class path with it and with what it was compiled against. */
fun Task.compileJava(sources: Iterable<File>, against: String): String {
    val classes = resultsOf(name).resolve("classes")
    run("javac failed", "javac", "-cp", against, "-d", classes.path, *sources.map { it.path }.toTypedArray())
    return "$classes${File.pathSeparator}$against"
}

/** A list of names, one a line; # starts a comment. */
fun namesIn(list: File) = list.readLines().map { it.trim() }.filter { it.isNotEmpty() && !it.startsWith("#") }

fun firstLine(text: String) = text.lineSequence().first().take(200)

/**
 * What came of a gate's programs. Those in its list must be the same in both compilers; another one is only
 * reported, so that a program dampfr cannot compile yet can be there before dampfr can.
 */
class Results(val gate: String, val list: File, names: Collection<String>) {
    private val listed = names.toSet()
    private val same = mutableSetOf<String>()
    private val skipped = sortedMapOf<String, String>()
    private val different = sortedMapOf<String, String>()

    fun same(program: String) { same += program }
    fun skipped(program: String, why: String) { skipped[program] = why }
    fun different(program: String, how: String) { different[program] = how }

    private fun print(title: String, programs: Map<String, String>) {
        if (programs.isEmpty()) return
        println("  $title (${programs.size}):")
        programs.forEach { (program, text) -> println("    ${if (program in listed) "*" else "-"} $program  $text") }
    }

    fun print(all: Int) {
        println()
        println("$gate: $all programs, ${same.size} the same in both compilers, ${skipped.size} skipped")
        println("  of the ${listed.size} in ${list.name}, which must be: ${same.count { it in listed }}")
        print("skipped", skipped)
        print("different", different)
        val more = (same - listed).sorted()
        if (more.isNotEmpty()) println("  the same, but not in ${list.name} (add them): ${more.joinToString()}")
    }

    fun check() {
        val missing = (listed - same).sorted()
        if (missing.isNotEmpty()) {
            throw GradleException("$gate: not the same in both compilers, or not there, but in ${list.name}: ${missing.joinToString()}")
        }
    }
}

/**
 * The gate most are: for each program, a command of dampfr and a Java class that asks dampf the same print a
 * text, and the two must be equal. Both end with exit code 2 for a program they leave out.
 */
fun textGate(
    name: String,
    about: String,
    crate: String,                          // the crate with the list, and the Java class in its java-side/
    list: String,
    java: String,                           // the Java class; its source, and others it needs
    javaSources: List<String> = listOf(java.substringAfterLast('.')),
    javaArguments: (File) -> List<String> = { listOf(it.path, kitInclude.path) },
    jvm: List<String> = javaForOneProgram,
    dampfr: String,                         // dampfr's program
    dampfrArguments: (File) -> List<String>,
    programs: FileCollection = execTests,
) = gate(name, about) {
    val crateDir = dampfrWorkspace.dir(crate).asFile
    val sources = javaSources.map { crateDir.resolve("java-side/$it.java") }
    val listFile = crateDir.resolve(list)
    inputs.files(sources, listFile, programs, execAssembly)
    inputs.dir(kitInclude)
    doLast {
        val out = emptyResults()
        val classPath = compileJava(sources, classPath(dampfClasses))
        val results = Results(name, listFile, namesIn(listFile))
        val files = programs.files.sortedBy { it.name }
        fun text(program: File, compiler: String) = out.resolve("${program.nameWithoutExtension}.$compiler.txt")
        val runs = inParallel(files) {
            // (Java first: dampfrTimingDiff's command reads a file that Java writes)
            runInto(text(it, "java"), jvm + listOf("-cp", classPath, java) + javaArguments(it)) to
                runInto(text(it, "dampfr"), listOf(dampfrProgram(dampfr)) + dampfrArguments(it))
        }
        for ((file, run) in files.zip(runs)) {
            val program = file.nameWithoutExtension
            val (javaRun, dampfrRun) = run
            val (javaExit, javaError) = javaRun
            val (dampfrExit, dampfrError) = dampfrRun
            when {
                javaExit == 2 -> results.skipped(program, "$java: ${firstLine(javaError)}")
                javaExit != 0 -> results.different(program, "$java, exit $javaExit: ${firstLine(javaError)}")
                dampfrExit == 2 -> results.skipped(program, "$dampfr: ${firstLine(dampfrError)}")
                dampfrExit != 0 -> results.different(program, "$dampfr, exit $dampfrExit: ${firstLine(dampfrError)}")
                text(file, "java").readBytes().contentEquals(text(file, "dampfr").readBytes()) -> results.same(program)
                else -> {
                    val diff = out.resolve("$program.diff.txt")
                    ProcessBuilder("diff", "-u", text(file, "java").path, text(file, "dampfr").path)
                        .redirectErrorStream(true).redirectOutput(diff).start().waitFor()
                    results.different(program, "see build/$name/${diff.name}")
                }
            }
        }
        results.print(files.size)
        results.check()
    }
}

// ---- unit tests and clippy

// dampfrSingleStepSuites: the SingleStepTests suites of the 65816 and the SPC700, which dampfr-emu's tests run
// (`..._matches_the_suite`), each at the commit in compiler/dampfr/emu/single-step-suites.txt (ADR-6HED5ARN):
// the first 200,000 bytes of each opcode's file, about 100 MB together, downloaded once into
// ~/.cache/dampf/single-step/<suite>-<commit>, which CI keeps in its cache. A folder gets the file `complete`
// after its last file; the folders of other commits are deleted.
val singleStepPins = dampfrWorkspace.file("emu/single-step-suites.txt").asFile
val singleStepRoot = File(System.getProperty("user.home"), ".cache/dampf/single-step")
val dampfrSingleStepSuites = tasks.register("dampfrSingleStepSuites") {
    group = "verification"
    description = "Downloads the SingleStepTests suites of the 65816 and the SPC700 that dampfr-emu's tests run, once"
    inputs.file(singleStepPins)
    onlyIf { cargoAvailable() }
    doLast {
        val client = java.net.http.HttpClient.newBuilder().followRedirects(java.net.http.HttpClient.Redirect.NORMAL)
            .connectTimeout(java.time.Duration.ofSeconds(30)).build()
        val pins = singleStepPins.readLines().map { it.substringBefore('#').trim() }.filter { it.isNotEmpty() }
            .map { it.split(Regex("\\s+")) }
        for ((suite, repository, commit, file) in pins) {
            val folder = singleStepRoot.resolve("$suite-$commit")
            singleStepRoot.listFiles { f -> f.name.startsWith("$suite-") && f != folder }?.forEach { it.deleteRecursively() }
            if (folder.resolve("complete").isFile) continue
            folder.mkdirs()
            println("dampfrSingleStepSuites: downloading $repository at $commit into $folder")
            val pool = java.util.concurrent.Executors.newFixedThreadPool(8)
            try {
                val jobs = (0..255).map { op ->
                    val path = file.replace("XX", "%02x".format(op))
                    val target = folder.resolve(path.substringAfterLast('/'))
                    pool.submit<Unit> {
                        if (target.isFile) return@submit
                        val request = java.net.http.HttpRequest.newBuilder(
                            java.net.URI.create("https://raw.githubusercontent.com/$repository/$commit/$path"))
                            .header("Range", "bytes=0-199999").timeout(java.time.Duration.ofMinutes(2)).build()
                        var problem: String? = null
                        for (attempt in 1..3) {
                            problem = runCatching {
                                val response = client.send(request, java.net.http.HttpResponse.BodyHandlers.ofByteArray())
                                // 206 with the range, or 200 with the whole file if the server ignores it
                                if (response.statusCode() != 206 && response.statusCode() != 200) return@runCatching "HTTP ${response.statusCode()}"
                                val part = folder.resolve("${target.name}.download")
                                part.writeBytes(response.body().copyOf(minOf(response.body().size, 200_000)))
                                java.nio.file.Files.move(part.toPath(), target.toPath(), java.nio.file.StandardCopyOption.ATOMIC_MOVE)
                                null
                            }.getOrElse { it.toString() }
                            if (problem == null) return@submit
                            Thread.sleep(2000L * attempt)
                        }
                        throw GradleException("dampfrSingleStepSuites: $repository/$commit/$path: $problem")
                    }
                }
                jobs.forEach { it.get() }
            } finally {
                pool.shutdownNow()
            }
            folder.resolve("complete").writeText("$repository $commit\n")
        }
    }
}

// dampfrTest: the unit tests of the five crates, in a debug build: there Rust checks every calculation for
// an overflow, which the release build that the other tasks run does not. The single-step suites must be there.
val dampfrTest = tasks.register("dampfrTest") {
    val log = layout.buildDirectory.file("dampfrTest/output.txt")
    description = "Runs dampfr's unit tests in a debug build (cargo test)"
    dependsOn(dampfrSingleStepSuites)
    inputs.files(dampfrSources())
    inputs.property("rust", rustVersion)
    outputs.file(log)
    onlyIf { cargoAvailable() }
    doLast {
        val exit = cargo(log.get().asFile, "test", "--workspace", "--no-fail-fast",
            environment = mapOf("DAMPFR_SINGLE_STEP" to singleStepRoot.path))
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

// dampfrVersion: dampfr prints the kit's version (`dampfr --version`) from compiler/dampfr/Cargo.toml, which must be
// the one of build.gradle.kts. Cargo is not needed for that, so it runs without it too.
val dampfrVersion = tasks.register("dampfrVersion") {
    group = "verification"
    description = "Checks that dampfr's version in compiler/dampfr/Cargo.toml is the kit's"
    val manifest = dampfrWorkspace.file("Cargo.toml").asFile
    val codegen = codegenDir.resolve("Cargo.toml")
    val kit = project.version.toString()
    inputs.files(manifest, codegen)
    inputs.property("version", kit)
    val stamp = layout.buildDirectory.file("dampfrVersion/ok.txt")
    outputs.file(stamp)
    doLast {
        val workspace = Regex("""(?s)\[workspace\.package].*?\nversion = "([^"]*)"""").find(manifest.readText())?.groupValues?.get(1)
        if (workspace != kit) {
            throw GradleException("dampfrVersion: compiler/dampfr/Cargo.toml has version ${workspace ?: "(none)"} in [workspace.package], " +
                "build.gradle.kts $kit: make them the same")
        }
        if (!codegen.readText().contains("\nversion.workspace = true")) {
            throw GradleException("dampfrVersion: compiler/dampfr/codegen/Cargo.toml, the crate of dampfr, must take the workspace's version (version.workspace = true)")
        }
        stamp.get().asFile.writeText("$kit\n")
        println("dampfrVersion: dampfr $kit, as the kit")
    }
}

// dampfrClippy: Rust's own checker over the programs and the tests; a warning fails the build, as javac's do.
// The rules are in compiler/dampfr/Cargo.toml. Every Rust brings new ones, so they count in the version of
// compiler/dampfr/rust-toolchain.toml only, which CI uses; another Rust on this machine just prints its warnings.
val dampfrClippy = tasks.register("dampfrClippy") {
    val log = layout.buildDirectory.file("dampfrClippy/output.txt")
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

// dampfrTestsApart: a test module in a crate's src is a file of its own (`#[cfg(test)] mod tests;` with the module in
// tests.rs next to its source), never a block inside the source: dampfrOwnCoverage leaves out the files named tests.rs
// and those in tests/, so test code does not count as code that is tested (ADR-6HDA8QTS).
val dampfrTestsApart = tasks.register("dampfrTestsApart") {
    val sources = fileTree(dampfrWorkspace) { include("*/src/**/*.rs") }
    val done = layout.buildDirectory.file("dampfrTestsApart/done.txt")
    group = "verification"
    description = "Checks that every test module in dampfr's src is a file of its own"
    inputs.files(sources)
    outputs.file(done)
    doLast {
        val inline = Regex("""^\s*(pub(\([^)]*\))?\s+)?mod\s+\w+\s*\{""")
        val found = mutableListOf<String>()
        for (file in sources.files.sorted()) {
            val lines = file.readLines()
            for ((i, line) in lines.withIndex()) {
                if (line.trim() != "#[cfg(test)]") continue
                // the item the attribute is on, past further attributes and comments
                val item = lines.drop(i + 1).firstOrNull { val t = it.trim(); t.isNotEmpty() && !t.startsWith("#[") && !t.startsWith("//") }
                if (item != null && inline.containsMatchIn(item)) {
                    found += "${file.relativeTo(dampfrWorkspace.asFile).invariantSeparatorsPath}:${i + 1}"
                }
            }
        }
        if (found.isNotEmpty()) {
            throw GradleException("dampfrTestsApart: a test module inside a source file counts as code to test in " +
                "dampfrOwnCoverage. Move it to tests.rs next to its source and write `mod tests;` in its place:\n" +
                found.joinToString("\n") { "  $it" })
        }
        done.get().asFile.writeText("${sources.files.size} files\n")
    }
}

// dampfrOwnCoverage: the share of each crate's lines that dampfr's own tests run: `cargo test` alone, without the
// programs of the tasks below, which check what they run only by comparing with dampf (ADR-6HBRXJ9A). No crate
// may fall below its floor in compiler/dampfr/coverage-floors.txt; a pull request that adds tests raises the floor
// of its crate to what it reached. The tests run in a debug build with counters, in a target folder of its own
// (build/dampfrOwnCoverage/target). Without llvm-cov the task is skipped, but not in CI.
val dampfrOwnCoverage = tasks.register("dampfrOwnCoverage") {
    val floorsFile = dampfrWorkspace.file("coverage-floors.txt").asFile
    val work = layout.buildDirectory.dir("dampfrOwnCoverage")
    val summary = layout.buildDirectory.file("dampfrOwnCoverage/summary.txt")
    group = "verification"
    description = "Checks that dampfr's own tests run as much of each crate as compiler/dampfr/coverage-floors.txt asks"
    dependsOn(dampfrSingleStepSuites)
    inputs.files(dampfrSources())
    inputs.property("rust", rustVersion)
    outputs.file(summary)
    onlyIf {
        cargoAvailable() && (llvmTools() != null || run {
            val problem = "dampfrOwnCoverage needs llvm-profdata and llvm-cov: $llvmToolsHint"
            if (inCi) {
                logger.error(problem)
                throw GradleException(problem)
            }
            logger.warn("$problem; skipped")
            false
        })
    }
    doLast {
        val (profdata, cov) = llvmTools()!!
        val dir = work.get().asFile
        val counts = dir.resolve("counts").also { it.deleteRecursively(); it.mkdirs() }
        // (%8m: the processes add their counts to eight files instead of writing one each)
        val environment = mapOf("RUSTFLAGS" to "-C instrument-coverage", "CARGO_TARGET_DIR" to dir.resolve("target").path,
            "LLVM_PROFILE_FILE" to counts.resolve("%8m.profraw").path, "DAMPFR_SINGLE_STEP" to singleStepRoot.path)
        val log = dir.resolve("cargo.txt")
        val test = arrayOf("test", "--workspace", "--lib", "--bins", "--tests")
        // (with the single-step suites, which dampfrSingleStepSuites downloads at fixed commits, ADR-6HED5ARN)
        if (cargo(log, *test, "--no-fail-fast", environment = environment) != 0) {
            throw GradleException("dampfrOwnCoverage: cargo test failed; dampfrTest says which test, $log all of it")
        }
        // the programs of the tests, which hold the counters' places; Cargo names them
        cargo(log, *test, "--no-run", "--message-format=json", environment = environment)
        val programs = log.readLines().mapNotNull { Regex("\"executable\":\"([^\"]+)\"").find(it)?.groupValues?.get(1) }
        val data = dir.resolve("all.profdata").path
        printed("dampfrOwnCoverage", profdata, "merge", "-sparse", "-o", data, *counts.listFiles()!!.map { it.path }.toTypedArray())
        val export = printed("dampfrOwnCoverage", cov, "export", "-summary-only", programs.first(),
            *programs.drop(1).flatMap { listOf("-object", it) }.toTypedArray(), "-instr-profile=$data",
            "-ignore-filename-regex=/tests/|/tests\\.rs$|/rustc/|/\\.cargo/")

        // the lines of each crate, and those the tests ran
        val lines = sortedMapOf<String, Pair<Int, Int>>()
        @Suppress("UNCHECKED_CAST")
        val files = ((groovy.json.JsonSlurper().parseText(export) as Map<String, Any>)["data"] as List<Map<String, Any>>)
            .first()["files"] as List<Map<String, Any>>
        for (file in files) {
            val crate = File(file["filename"] as String).relativeTo(dampfrWorkspace.asFile).invariantSeparatorsPath.substringBefore('/')
            @Suppress("UNCHECKED_CAST")
            val counted = (file["summary"] as Map<String, Map<String, Number>>)["lines"]!!
            val (all, run) = lines[crate] ?: (0 to 0)
            lines[crate] = (all + counted["count"]!!.toInt()) to (run + counted["covered"]!!.toInt())
        }
        // a share in tenths of a per cent, rounded down, as the floors are written
        fun share(all: Int, run: Int) = (run * 1000L / all) / 10.0

        val floors = floorsFile.readLines().map { it.substringBefore('#').trim() }.filter { it.isNotEmpty() }
            .associate { line -> line.split(Regex("\\s+")).let { it[0] to it[1].toDouble() } }
        val problems = mutableListOf<String>()
        val text = StringBuilder("crate      lines     run   share   floor\n")
        for ((crate, counted) in lines) {
            val (all, run) = counted
            val reached = share(all, run)
            val floor = floors[crate]
            text.append("%-9s %6d  %6d  %5.1f %%  %s\n".format(crate, all, run, reached, floor?.let { "%5.1f %%".format(it) } ?: "none"))
            when {
                floor == null -> problems += "$crate has no floor in ${floorsFile.name}: add it with ${"%.1f".format(reached)}"
                reached < floor -> problems += "$crate: its own tests run ${"%.1f".format(reached)} % of its lines, below its floor of " +
                    "${"%.1f".format(floor)} %. Add tests for the new code, or bring back the ones taken away"
                reached > floor -> text.append("  (${"%.1f".format(reached)} is above the floor: raise it in ${floorsFile.name})\n")
            }
        }
        floors.keys.filter { it !in lines }.forEach { problems += "${floorsFile.name} names $it, which is no crate of dampfr" }
        val total = lines.values.fold(0 to 0) { a, b -> (a.first + b.first) to (a.second + b.second) }
        text.append("%-9s %6d  %6d  %5.1f %%\n".format("all", total.first, total.second, share(total.first, total.second)))
        println()
        println("dampfrOwnCoverage: the lines of each crate that dampfr's own tests run")
        text.lines().filter { it.isNotEmpty() }.forEach { println("  $it") }
        if (problems.isNotEmpty()) {
            throw GradleException("dampfrOwnCoverage:\n" + problems.joinToString("\n") { "  $it" })
        }
        summary.get().asFile.writeText(text.toString())
    }
}

// ---- the parts of the compiler, each printed as text

val dampfrFrontendDiff = textGate("dampfrFrontendDiff",
    "Compares dampfr's syntax tree with its types with dampf's, for every execution test",
    crate = "frontend", list = "known-passing.txt", java = "AstDump",
    dampfr = "dampfr-frontend", dampfrArguments = { listOf("ast-dump", "-I", kitInclude.path, it.path) })

fun mirGate(name: String, about: String, list: String, java: String, command: String, jvm: List<String> = javaForOneProgram) =
    textGate(name, about, crate = "mir", list = list, java = java, jvm = jvm,
        dampfr = "dampfr-mir", dampfrArguments = { listOf(command, "-I", kitInclude.path, it.path) })

val dampfrMirTextDiff = mirGate("dampfrMirTextDiff",
    "Compares dampfr's MIR with dampf's, for every execution test",
    list = "known-passing.txt", java = "MirText", command = "mir")

// (The programs that wait for an interrupt run to the interpreter's limit and are skipped. Both of the JVM's
// compilers get there in a quarter of the time the first alone takes.)
val dampfrMirRunDiff = mirGate("dampfrMirRunDiff",
    "Compares the globals at the end of every execution test in the MIR interpreters of both compilers",
    list = "run-known-passing.txt", java = "MirGlobals", command = "run", jvm = listOf("java", "-XX:+UseSerialGC"))

val dampfrMirOptDiff = mirGate("dampfrMirOptDiff",
    "Compares dampfr's optimised MIR with dampf's, for every execution test",
    list = "opt-known-passing.txt", java = "MirOptText", command = "mir-opt")

val dampfrMirAnalysisDiff = mirGate("dampfrMirAnalysisDiff",
    "Compares what both compilers know of ranges, counted loops and hints, for every execution test",
    list = "analysis-known-passing.txt", java = "RangesDump", command = "ranges")

fun codegenGate(name: String, about: String, list: String, java: String, command: String) =
    textGate(name, about, crate = "codegen", list = list, java = java,
        dampfr = "dampfr-dump", dampfrArguments = { listOf(command, "-I", kitInclude.path, it.path) })

val dampfrWeightsDiff = codegenGate("dampfrWeightsDiff",
    "Compares the weight of every block in both compilers, for every execution test",
    list = "weights-known-passing.txt", java = "dampf.backend.WeightsDump", command = "weights")

val dampfrFrameLayoutDiff = codegenGate("dampfrFrameLayoutDiff",
    "Compares the frames of the functions in both compilers, for every execution test",
    list = "frame-layout-known-passing.txt", java = "dampf.backend.FrameLayoutDump", command = "frame-layout")

// Java writes a bundle of what dampf's code generator made (MIR, LIR, the bounds of the loops), and dampfr finds
// the bounds of the functions in it: so without dampfr's own code generator.
fun bundle(program: File) = resultsOf("dampfrTimingDiff").resolve("${program.nameWithoutExtension}.bundle.txt").path
val dampfrTimingDiff = textGate("dampfrTimingDiff",
    "Compares the best and worst cases of the functions in both compilers, for every execution test",
    crate = "codegen", list = "timing-known-passing.txt",
    java = "dampf.backend.TimingDump", javaArguments = { listOf(it.path, "--bundle", bundle(it), kitInclude.path) },
    dampfr = "dampfr-dump", dampfrArguments = { listOf("timing", bundle(it)) })

val dampfrLirTextDiff = textGate("dampfrLirTextDiff",
    "Compares what both compilers print of the LIR they read, for every sample in codegen/samples",
    crate = "codegen", list = "lir-text-known-passing.txt",
    java = "LirRoundtrip", javaArguments = { listOf(it.path) },
    dampfr = "dampfr-dump", dampfrArguments = { listOf("lir-text", it.path) },
    programs = fileTree(codegenDir.resolve("samples")) { include("*.s") })

// (dampf unpacks its headers to a folder with a random name if it is not told where they are, and the name
// would be in the LIR.)
fun lirGate(name: String, about: String, list: String, vararg flags: String) = textGate(name, about,
    crate = "codegen", list = list,
    java = "dampf.backend.LirDump", javaSources = listOf("AsmPrograms", "LirDump"),
    javaArguments = { flags.toList() + listOf(it.path, kitInclude.path) },
    jvm = javaForOneProgram + "-Ddampf.include=$dampfHeaders",
    dampfr = "dampfr-dump",
    dampfrArguments = { listOf("lir-dump", "--headers-dir", dampfHeaders.path, "-I", kitInclude.path) + flags + it.path },
    programs = execTests + fileTree(fixtures) { include("*.c") })

val dampfrLirDiff = lirGate("dampfrLirDiff",
    "Compares dampfr's LIR with dampf's, for every execution test and fixture",
    list = "lir-known-passing.txt")

// dampf never compiles so; it shows the code generator more shapes of MIR.
val dampfrLirRawMirDiff = lirGate("dampfrLirRawMirDiff",
    "Compares dampfr's LIR with dampf's with the MIR optimizer off in both",
    list = "lir-raw-mir-known-passing.txt", "--raw-mir")

// ---- whole programs

// dampfrPreprocessDiff: dampf's preprocessor in Rust (compiler/dampfr/frontend/src/pp) against Java's. The text with its
// line markers must be the same byte for byte, and an error the same message at the same place, for
// the cases of compiler/dampfr/frontend/fixtures/preprocess/cases.txt (PreprocessTest's and every error there is), the
// files of OracleTest, every file of the 12 examples' SNES builds with the folders and defines of the
// kit's build, and the programs of RandomMacros for the seeds 1 to 300 (-PppSeeds=N: 1 to N).
// compiler/dampfr/codegen/java-side/PreprocessDump.java makes Java's side and the list of the cases.
val dampfrPreprocessDiff = gate("dampfrPreprocessDiff", "Compares dampfr's preprocessed text and errors with dampf's") {
    val javaSide = listOf(codegenDir.resolve("java-side/PreprocessDump.java"),
        dampfDir.resolve("src/test/java/dampf/frontend/pp/RandomMacros.java"))
    val seeds = (findProperty("ppSeeds") ?: "300").toString()
    inputs.property("seeds", seeds)
    inputs.dir(frontendDir.resolve("fixtures"))
    inputs.files(javaSide, cliClasses)
    inputs.files(fileTree(dampfDir.resolve("src/test/resources")) { include("exec/**", "spelling/**", "style/**") })
    inputs.files(fileTree("lib") { include("include/**", "snes/**") })
    inputs.files(fileTree("examples") { exclude("*/build/**") })
    dependsOn(":cli:classes")
    doLast {
        val results = emptyResults().resolve("results")
        results.mkdirs()
        run("PreprocessDump failed", "java", "-Ddampf.include=$dampfHeaders", "-cp", compileJava(javaSide, classPath(dampfClasses, cliClasses)),
            "dampf.frontend.pp.PreprocessDump", results.path,
            frontendDir.resolve("fixtures/preprocess/cases.txt").path, frontendDir.resolve("fixtures/preprocess/files").path, seeds)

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
            val dampfrExit = ProcessBuilder(listOf(dampfrProgram("dampfr-frontend"), "preprocess", "--headers-dir", dampfHeaders.path) + fields.drop(2))
                .directory(projectDir).redirectOutput(text).redirectError(error).start().waitFor()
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

// dampfrRomDiff: the ROM and the timing report of every execution test and fixture (fixtures/*.c; fixtures/rom,
// what globals and their data can look like; fixtures/interrupts, programs with interrupt handlers).
//
// Where the ROMs differ, the task says on which side. It is the code when the two programs' assembly is the
// same but for the bodies of the functions, and dampfr makes dampf's own ROM out of dampf's assembly: then the
// data, the layout, the header and the runtime are right, and the difference is one dampfrLirDiff has as well.
// Anything else is a fault of the ROM side and fails the task, listed or not.
val dampfrRomDiff = gate("dampfrRomDiff", "Compares dampfr's ROMs and timing reports with dampf's, for every execution test and fixture") {
    val programs = execTests + fileTree(fixtures) { include("*.c", "rom/*.c", "interrupts/*.c") }
    val list = codegenDir.resolve("known-passing.txt")
    inputs.files(programs, execAssembly, fileTree(fixtures) { include("rom/asm/*.s") }, list)
    inputs.dir(kitInclude)
    doLast {
        val out = emptyResults()
        val classPath = classPath(dampfClasses)
        val dampfr = dampfrProgram("dampfr")
        val results = Results(name, list, namesIn(list))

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
            val (exit, error) = runInto(dir.resolve("link.txt"),
                listOf(dampfr, "link") + assemblyModules(dir, name).map { it.path } + listOf("-o", linked.path))
            return when {
                exit != 0 -> "link of dampf's assembly: ${firstLine(error)}"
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

        val files = programs.files.sortedBy { it.name }
        val runs = inParallel(files) { c ->
            val name = c.nameWithoutExtension
            // a folder each: both write the assembly of every module next to the ROM
            val (dampfrDir, javaDir) = listOf("dampfr", "java").map { out.resolve("$it-$name").apply { mkdirs() } }
            val common = listOf("-I", kitInclude.path, "--entry", "test_main", c.path)
            runInto(dampfrDir.resolve("output.txt"), listOf(dampfr, "compile", "-o", dampfrDir.resolve("$name.sfc").path) + common) to
                runInto(javaDir.resolve("output.txt"), javaForOneProgram +
                    listOf("-cp", classPath, "dampf.Main", "build", "-o", javaDir.resolve("$name.sfc").path) + common)
        }
        val notCompiled = mutableListOf<String>()
        val romSideDiffers = mutableListOf<String>()
        val timingDiffers = mutableListOf<String>()
        for ((c, run) in files.zip(runs)) {
            val name = c.nameWithoutExtension
            val (dampfrDir, javaDir) = listOf("dampfr", "java").map { out.resolve("$it-$name") }
            val (dampfrExit, dampfrError) = run.first
            val (javaExit, javaError) = run.second
            if (dampfrExit !in listOf(0, 2) || javaExit != 0) {
                notCompiled += name
                results.different(name, if (javaExit != 0) "dampf, exit $javaExit: ${firstLine(javaError)}"
                    else "dampfr, exit $dampfrExit: ${firstLine(dampfrError)}")
                continue
            }
            // also for a program dampfr cannot compile yet
            val linkFault = linkFault(javaDir, name)
            if (linkFault != null) romSideDiffers += name
            if (dampfrExit == 2) {
                results.skipped(name, listOfNotNull(firstLine(dampfrError), linkFault).joinToString("; "))
                continue
            }
            fun same(file: String) = dampfrDir.resolve(file).readBytes().contentEquals(javaDir.resolve(file).readBytes())
            if (same("$name.sfc")) {
                when {
                    !same("$name.timing.txt") -> {
                        timingDiffers += name
                        results.different(name, "the same ROM, another timing report (.timing.txt)")
                    }
                    linkFault != null -> results.different(name, linkFault)
                    else -> results.same(name)
                }
                continue
            }
            // the rest of the assembly: the code is all that may differ
            val java = assemblyModules(javaDir, name).flatMap { withoutCode(it) }
            val rust = assemblyModules(dampfrDir, name).flatMap { withoutCode(it) }
            val line = (0 until maxOf(java.size, rust.size)).firstOrNull { java.getOrNull(it) != rust.getOrNull(it) }
            if (line != null) romSideDiffers += name
            results.different(name, linkFault
                ?: if (line != null) "besides code: dampf '${java.getOrNull(line)}', dampfr '${rust.getOrNull(line)}'"
                else "only the code of functions (see dampfrLirDiff)")
        }
        results.print(files.size)
        results.check()
        if (timingDiffers.isNotEmpty()) {
            throw GradleException("$name: the timing report of ${timingDiffers.joinToString()} is not dampf's")
        }
        val broken = (romSideDiffers + notCompiled).distinct()
        if (broken.isNotEmpty()) {
            throw GradleException("$name: wrong besides the functions' code, or not compiled: ${broken.joinToString()}")
        }
    }
}

// dampfrLirRunDiff: does dampfr's code compute the right values? For every execution test the functions of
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
fun lirRunGate(name: String, about: String, raw: Boolean) = gate(name, about) {
    val list = codegenDir.resolve("lir-run-known-passing.txt")
    val javaSide = listOf("AsmPrograms", "LirDump", "InterruptCheck", "LirRun").map { codegenDir.resolve("java-side/$it.java") }
    val interrupts = fixtures.resolve("interrupts")
    inputs.files(javaSide, dampfTestClasses)
    if (!raw) inputs.file(list)
    listOf(interrupts, execDir, kitInclude).forEach { inputs.dir(it) }
    // with the execution tests' own classes: the PC's values and the emulator come from them
    dependsOn(":dampf:testClasses")
    doLast {
        val results = emptyResults().resolve("results")
        run("dampfr's code computes wrong results in a listed test, or the control failed; see above",
            "java", "-Ddampf.include=compiler/dampf/src/main/resources/dampf/include",
            "-cp", compileJava(javaSide, classPath(dampfClasses, dampfTestClasses)), "dampf.exec.LirRun",
            *(if (raw) arrayOf("--raw-mir") else arrayOf()),
            dampfrProgram("dampfr-dump"), execDir.path, interrupts.path, results.path,
            *(if (raw) arrayOf() else arrayOf(list.path)))
    }
}

val dampfrLirRunDiff = lirRunGate("dampfrLirRunDiff",
    "Runs dampfr's code of every execution test in dampf's emulator and compares the values with the PC's", raw = false)
lirRunGate("dampfrLirRawMirRunDiff",
    "The same as dampfrLirRunDiff with the MIR optimizer off; only reports", raw = true)

// dampfrExamplesDiff: every example built by dampf and by `dampfr build` from the same argument
// file, the one the kit's build writes. The ROMs of compiler/dampfr/codegen/examples-known-passing.txt must be
// identical, with the files beside them, the timing report too; of the others only the functions' code may differ, and their
// check.txt must play the same in dampf's emulator. compiler/dampfr/codegen/java-side/ExampleDiff.java does it.
// -PexampleJobs=1 builds one at a time, for the compile times it prints.
val dampfrExamplesDiff = gate("dampfrExamplesDiff", "Builds every example with both compilers, compares the ROMs and plays the checks") {
    val javaSide = codegenDir.resolve("java-side/ExampleDiff.java")
    val list = codegenDir.resolve("examples-known-passing.txt")
    val jobs = (findProperty("exampleJobs") ?: Runtime.getRuntime().availableProcessors()).toString()
    inputs.property("jobs", jobs)
    inputs.files(javaSide, list, cliClasses)
    inputs.dir("lib")
    inputs.files(fileTree("examples") { exclude("*/build/**") })
    dependsOn(":cli:classes")
    doLast {
        val examples = emptyResults().resolve("examples")
        run("an example regressed or is wrong; see above", "java", "-Ddampf.include=$dampfHeaders",
            "-cp", compileJava(listOf(javaSide), classPath(dampfClasses, cliClasses)),
            "superdevkit.project.ExampleDiff", examples.path, dampfrProgram("dampfr"), dampfHeaders.path, list.path, jobs)
    }
}

// dampfrRefusedDiff: what dampf refuses, dampfr refuses as well, and what dampf warns about, it
// warns about: the whole output of `build` must be the same text, places included, and the exit code. So must
// that of `check` for every case (where a file is no C, only the line of its first error).
// The cases: compiler/dampfr/codegen/fixtures/refused (every error and warning of dampf in every-error.txt, the
// programs of Java's tests of its errors in java-tests.txt, dampf's own faults, and programs that are a
// file: interrupt handlers, budgets, the IRQ's window, assembly that does not do what its C body does),
// the warnings test, and the execution tests and random programs (seeds 1 to 10; -PrefusedSeeds=N: 1 to
// N), which dampf accepts and dampfr must not refuse. compiler/dampfr/codegen/java-side/RefusedDump.java makes Java's
// side. The programs that are a file also go through `compile`, and their timing reports are compared.
// The text of an error where a file is no C at all is ANTLR's, so only the line and the exit code are
// compared. Where dampf itself is wrong, expected-differences.txt names the case and says what dampfr does
// instead; nothing else may differ, and a case in that list must.
val dampfrRefusedDiff = gate("dampfrRefusedDiff", "Checks that dampfr refuses the programs dampf refuses, with the same messages") {
    val refused = fixtures.resolve("refused")
    val tests = dampfDir.resolve("src/test")
    val javaSide = listOf(codegenDir.resolve("java-side/RefusedDump.java"),
        tests.resolve("java/dampf/exec/RandomProgram.java"), tests.resolve("java/dampf/exec/RandomLoopProgram.java"))
    val accepted = listOf("warnings", "exec").map { tests.resolve("resources/$it") }
    val seeds = (findProperty("refusedSeeds") ?: "10").toString()
    inputs.property("seeds", seeds)
    (accepted + refused + kitInclude).forEach { inputs.dir(it) }
    inputs.files(javaSide)
    doLast {
        val cp = classPath(dampfClasses)
        val results = emptyResults().resolve("cases")
        results.mkdirs()
        val kit = kitInclude.path
        val headers = dampfDir.resolve("build/resources/main/dampf/include").path
        val programs = (accepted + refused).flatMap { it.listFiles { f -> f.name.endsWith(".c") }!!.sorted() }
        run("RefusedDump failed", "java", "-cp", compileJava(javaSide, cp), "dampf.exec.RefusedDump", results.path, kit, seeds,
            *listOf("java-tests", "every-error", "java-faults").map { refused.resolve("$it.txt").path }.toTypedArray(), *programs.map { it.path }.toTypedArray())

        val dampfrBin = dampfrProgram("dampfr")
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
        // `check` with the same arguments: the same lines and exit code as dampf check
        fun check(fields: List<String>): Pair<String, Int> {
            val process = ProcessBuilder(listOf(dampfrBin, "check", "-I", kit, "--headers-dir", headers, "--entry", "test_main") +
                fields.drop(2)).redirectErrorStream(true).start()
            val text = process.inputStream.bufferedReader().readText()
            val exit = process.waitFor()
            results.resolve(fields[0]).resolve("dampfr.check.txt").writeText(text)
            return text to exit
        }
        val indexed = cases.map { it.split('\t') }
        val checkCounts = sortedMapOf<String, Int>()
        val checkDiffer = mutableListOf<String>()
        for ((fields, result) in indexed.zip(inParallel(indexed) { check(it) })) {
            val folder = results.resolve(fields[0])
            val (dampfr, exit) = result
            val dampf = folder.resolve("dampf.check.txt").readText()
            val dampfExit = folder.resolve("dampf.check.exit").readText()
            val notC = folder.resolve("dampf.exit").readText() == "2"
            // (where a file is no C, the errors are ANTLR's, several where dampfr has one: of them only the file and line
            // of the first are compared, as for `build`, and the other lines, but for dampfr's note that the C is outside
            // the subset, where dampf's parser has none)
            fun places(text: String) = text.lines().filterNot { it.startsWith("note: ") || it.startsWith("        ") }
                .map { it.replace(Regex("^(FAILS   [^:]*:\\d+):.*"), "$1") }
            // (where dampf is wrong, expected-differences.txt has dampfr's first line of `build`, which is its first error
            // in `check` too, unless dampf goes wrong only after the front end)
            val instead = expected[fields[1]]
            val first = dampfr.lineSequence().first().replace("$folder/", "")
            val same = if (instead != null) dampfr == dampf || exit == 1 && first == "FAILS   $instead"
                else exit.toString() == dampfExit && (if (notC) places(dampfr) == places(dampf) else dampfr == dampf)
            checkCounts.merge(if (instead != null) "faults of dampf" else if (dampfExit == "0") "pass"
                else if (notC) "fail, not C (lines only)" else "fail", 1, Int::plus)
            if (!same) {
                checkDiffer += "check: ${fields[1]} (${folder.name}/dampf.check.txt, dampfr.check.txt: exit $exit, dampf's $dampfExit)"
            }
        }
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
        println("  check: ${cases.size - checkDiffer.size} of ${cases.size} programs as dampf check; " +
            checkCounts.entries.joinToString { "${it.value} ${it.key}" })
        differ += wrong
        differ += checkDiffer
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
val dampfrArgumentsDiff = gate("dampfrArgumentsDiff", "Runs the command lines of fixtures/arguments/cases.txt in both compilers and compares all they do") {
    val cases = fixtures.resolve("arguments/cases.txt")
    inputs.dir(fixtures)
    inputs.dir(execDir)
    inputs.dir(kitInclude)
    doLast {
        val out = emptyResults()
        val kit = kitInclude.path
        val compilers = listOf(javaForOneProgram + listOf("-cp", classPath(dampfClasses), "dampf.Main"),
            listOf(dampfrProgram("dampfr")))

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

// dampfrEmuDiff: the ROMs dampf makes of the execution tests (dampfrRomDiff writes them), each run to its end in
// dampf's emulator and in dampfr-emu: clock, cycles, registers, interrupts, all of RAM and the audio RAM must
// be the same.
val dampfrEmuDiff = gate("dampfrEmuDiff", "Runs dampf's ROMs of the execution tests in both emulators and compares the state they end in") {
    val javaSide = dampfrWorkspace.file("emu/java-side/EmuState.java").asFile
    val roms = fileTree(layout.buildDirectory.dir("dampfrRomDiff")) { include("java-*/*.sfc"); exclude("**/*.linked.sfc") }
    inputs.files(javaSide, roms)
    dependsOn(dampfrRomDiff)
    doLast {
        emptyResults()
        fun lines(vararg command: String): List<String> {
            val process = ProcessBuilder(*command).redirectError(ProcessBuilder.Redirect.INHERIT).start()
            val lines = process.inputStream.bufferedReader().readLines()
            if (process.waitFor() != 0) throw GradleException("dampfrEmuDiff: ${command.take(5)} failed")
            return lines
        }
        val files = roms.files.map { it.path }.sorted().toTypedArray()
        val dampf = lines("java", "-cp", compileJava(listOf(javaSide), classPath(dampfClasses)), "EmuState", *files)
        val dampfr = lines(dampfrProgram("dampfr-emu"), "state", *files)
        val wrong = dampf.zip(dampfr).filter { (a, b) -> a != b }
        println()
        println("dampfrEmuDiff: ${dampf.size - wrong.size} of ${files.size} ROMs end in the same state in both emulators")
        wrong.forEach { (a, b) -> println("    * dampf:    $a\n      dampfr-emu: $b") }
        if (files.isEmpty() || dampf.size != files.size || dampfr.size != files.size || wrong.isNotEmpty()) {
            throw GradleException("dampfrEmuDiff: not every ROM ends in the same state; see above")
        }
    }
}

// ---- all of them are part of `check`, and so of every build

subprojects {
    plugins.withId("java") {
        tasks.named("check") {
            dependsOn(dampfrVersion, dampfrTest, dampfrClippy, dampfrTestsApart, dampfrOwnCoverage, dampfrFrontendDiff, dampfrPreprocessDiff,
                dampfrMirTextDiff, dampfrMirRunDiff, dampfrMirOptDiff, dampfrMirAnalysisDiff,
                dampfrLirTextDiff, dampfrLirDiff, dampfrLirRawMirDiff, dampfrLirRunDiff,
                dampfrWeightsDiff, dampfrFrameLayoutDiff, dampfrTimingDiff,
                dampfrRomDiff, dampfrExamplesDiff, dampfrRefusedDiff, dampfrArgumentsDiff, dampfrEmuDiff)
        }
    }
}

// ---- the reports on dampfr's code, for reading and not part of `check`, as dampf's are (-Pcoverage, cpd).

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
    dependsOn(dampfrRomDiff, dampfrExamplesDiff, dampfrRefusedDiff, dampfrPreprocessDiff, dampfrTimingDiff, dampfrSingleStepSuites)
    onlyIf { cargoAvailable() }
    doLast {
        fun output(vararg command: String) = printed("dampfrCoverage", *command)
        val (profdata, cov) = llvmTools() ?: throw GradleException("dampfrCoverage needs llvm-profdata and llvm-cov: $llvmToolsHint")

        val work = layout.buildDirectory.dir("dampfrCoverage").get().asFile
        val report = layout.buildDirectory.dir("reports/dampfrCoverage").get().asFile
        val (counts, programs) = listOf("counts", "programs").map { work.resolve(it) }
        listOf(counts, programs, report).forEach { it.deleteRecursively(); it.mkdirs() }
        // (%8m: the processes add their counts to eight files instead of writing one each)
        val environment = mapOf("RUSTFLAGS" to "-C instrument-coverage", "CARGO_TARGET_DIR" to work.resolve("target").path,
            "LLVM_PROFILE_FILE" to counts.resolve("%8m.profraw").path, "DAMPFR_SINGLE_STEP" to singleStepRoot.path)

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
        val kit = kitInclude.path
        val headers = dampfHeaders.path
        val calls = mutableListOf<Call>()
        fun build(arguments: List<String>, folder: File = projectDir, variables: Map<String, String> = mapOf()) {
            val rom = programs.resolve("${calls.size}").also { it.mkdirs() }.resolve("out.sfc").path
            calls += Call(listOf(dampfr) + arguments + listOf("-o", rom), folder, variables)
        }
        val execPrograms = execTests.map { it.path }
        for (c in execPrograms + fileTree(fixtures) { include("*.c", "rom/*.c", "interrupts/*.c") }.map { it.path }) {
            build(listOf("compile", "-I", kit, c, "--entry", "test_main"))
            calls += listOf(listOf("lir-dump"), listOf("lir-dump", "--raw-mir")).map {
                Call(listOf(dump) + it.take(1) + listOf("--headers-dir", headers, "-I", kit) + it.drop(1) + c) }
        }
        for (c in execPrograms) {
            calls += listOf("weights", "frame-layout").map { Call(listOf(dump, it, "-I", kit, c)) }
            calls += listOf("mir", "run", "mir-opt", "ranges").map { Call(listOf(mir, it, "-I", kit, c)) }
            calls += Call(listOf(frontend, "ast-dump", "-I", kit, c))
        }
        codegenDir.resolve("samples").listFiles { f -> f.name.endsWith(".s") }!!.forEach { calls += Call(listOf(dump, "lir-text", it.path)) }
        fileTree(layout.buildDirectory.dir("dampfrTimingDiff")) { include("*.bundle.txt") }.forEach { calls += Call(listOf(dump, "timing", it.path)) }
        examples.forEach { build(listOf("build", "@${it.path}")) }
        fun index(path: String) = layout.buildDirectory.file(path).get().asFile.readLines().map { it.split('\t').drop(2) }
        index("dampfrRefusedDiff/cases/index.txt").forEach { build(listOf("build", "-I", kit, "--headers-dir", headers, "--entry", "test_main") + it) }
        index("dampfrPreprocessDiff/results/index.txt").forEach { calls += Call(listOf(frontend, "preprocess", "--headers-dir", headers) + it) }
        val cases = fixtures.resolve("arguments/cases.txt")
        for (case in cases.readLines().filter { it.isNotBlank() && !it.startsWith("#") }) {
            val (variables, arguments) = case.split(" ").partition { it.matches(Regex("[A-Z_]+=.*")) }
            build(listOf("build", "-I", kit, "--entry", "test_main") + arguments, cases.parentFile,
                variables.associate { it.substringBefore("=") to it.substringAfter("=") })
        }
        fileTree(layout.buildDirectory.dir("dampfrRomDiff")) { include("java-*/*.s") }.groupBy { it.parentFile }.values
            .forEach { modules -> build(listOf("link") + modules.map { it.path }) }
        fileTree(layout.buildDirectory.dir("dampfrRomDiff")) { include("java-*/*.sfc"); exclude("**/*.linked.sfc") }
            .forEach { calls += Call(listOf(emulator, "state", it.path)) }

        val panics = inParallel(calls) { call ->
            val error = File.createTempFile("error", ".txt", programs)
            val process = ProcessBuilder(call.command).directory(call.folder)
                .redirectOutput(ProcessBuilder.Redirect.DISCARD).redirectError(error)
            process.environment() += environment + call.variables
            process.start().waitFor()
            // (not by the exit code: dampfr catches some panics and goes on)
            val lines = error.readLines()
            lines.indexOfFirst { "panicked at" in it }.takeIf { it >= 0 }
                ?.let { call.command.joinToString(" ") + "\n      " + lines.drop(it).take(2).joinToString(" ") }
        }.filterNotNull()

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

// dampfrMutants: mutation testing of dampfr with cargo-mutants (pinned below; the task installs it into
// build/tools). It changes dampfr's code in small ways, one at a time, and runs the unit tests and codegen's test
// against_dampf, which compares the ROMs of the programs in codegen/mutants-programs.txt with dampf's: a mutant that
// nothing notices is "missed", a place where a test is missing or the code does nothing. The report is in
// build/reports/dampfrMutants (missed.txt, caught.txt, outcomes.json).
//
// All of dampfr has 16,000 mutants, days of work; so it takes the lines changed since origin/develop (committed or not), or
// -PmutantsCrate=dampfr-asm (a crate), or -PmutantsFile=asm/src/asm/expr.rs (a file, from compiler/dampfr), and
// -PmutantsJobs=N mutants at once (default: a quarter of the processors). cargo-mutants copies the tree it works on
// once a job; dampfr reads dampf's headers and runtime from outside its workspace, so the task first puts a tree
// of its own, with them and the programs, into build/dampfrMutants/tree.
val cargoMutantsVersion = "27.1.0"
tasks.register("dampfrMutants") {
    group = "verification"
    description = "Mutation testing of dampfr (cargo-mutants): the changed lines, a crate or a file"
    dependsOn(":dampf:classes")
    onlyIf { cargoAvailable() }
    doLast {
        val work = layout.buildDirectory.dir("dampfrMutants").get().asFile
        val report = layout.buildDirectory.dir("reports/dampfrMutants").get().asFile
        val tool = layout.buildDirectory.dir("tools/cargo-mutants").get().asFile
        val mutants = tool.resolve("bin/cargo-mutants")
        val installed = runCatching { ProcessBuilder(mutants.path, "mutants", "--version").start().inputStream.bufferedReader().readText() }
            .getOrDefault("")
        if (cargoMutantsVersion !in installed) {
            run("cargo install failed", "cargo", "install", "cargo-mutants", "--version", cargoMutantsVersion, "--locked", "--root", tool.path)
        }

        // the tree: dampfr's workspace one level down, as in the repository, and what it reads beside it
        val tree = work.resolve("tree")
        tree.deleteRecursively()
        copy {
            from(dampfrWorkspace) { exclude("target/**", "Cargo.toml", "Cargo.lock", "rust-toolchain.toml"); into("compiler/dampfr") }
            from(dampfrWorkspace) { include("Cargo.lock", "rust-toolchain.toml") }
            from(dampfDir.resolve("src/main/resources")) { into("compiler/dampf/src/main/resources") }
            from(execDir) { into("compiler/dampf/src/test/resources/exec") }
            from(kitInclude) { into("lib/include") }
            into(tree)
        }
        val crates = Regex("members = \\[(.*?)]").find(dampfrWorkspace.file("Cargo.toml").asFile.readText())!!.groupValues[1]
        tree.resolve("Cargo.toml").writeText(dampfrWorkspace.file("Cargo.toml").asFile.readText()
            .replace("members = [$crates]", "members = [" + crates.split(",").joinToString(", ") { "\"compiler/dampfr/${it.trim().trim('"')}\"" } + "]"))

        // dampf's files of the programs, which the test compares with
        val reference = work.resolve("reference")
        reference.deleteRecursively()
        reference.mkdirs()
        val classPath = classPath(dampfClasses)
        val programs = namesIn(codegenDir.resolve("mutants-programs.txt"))
        // (from the top of the tree and with its relative paths, as the test runs dampfr: the timing report names
        // the files of assembly by the C file's folder)
        inParallel(programs) { program ->
            val name = File(program).nameWithoutExtension
            val process = ProcessBuilder(javaForOneProgram + listOf("-cp", classPath, "dampf.Main", "build",
                "-o", reference.resolve("$name.sfc").path, "--entry", "test_main", "-I", "lib/include", program))
                .directory(tree).redirectOutput(reference.resolve("$name.txt")).start()
            val error = process.errorStream.readBytes().toString(Charsets.UTF_8)
            process.waitFor() to error
        }.forEachIndexed { i, (exit, error) ->
            if (exit != 0) throw GradleException("dampfrMutants: dampf did not build ${programs[i]}: $error")
        }

        // the test against dampf's files, once without a mutant: cargo-mutants runs only the mutated crate's
        // tests there, so it would not notice that this one fails anyway and catches every mutant
        val check = ProcessBuilder("cargo", "test", "--package", "dampfr-codegen", "--test", "against_dampf", "--", "--include-ignored")
            .directory(tree).redirectErrorStream(true)
        check.environment() += mapOf("DAMPFR_REFERENCE" to reference.path, "CARGO_TARGET_DIR" to work.resolve("target").path)
        val checking = check.start()
        val checkOutput = checking.inputStream.bufferedReader().readText()
        if (checking.waitFor() != 0) {
            println(checkOutput)
            throw GradleException("dampfrMutants: dampfr's files are not dampf's even without a mutant; see above")
        }

        // what to mutate
        val what = providers.gradleProperty("mutantsFile").orNull?.let { listOf("--file", "compiler/dampfr/$it") }
            ?: providers.gradleProperty("mutantsCrate").orNull?.let { listOf("--package", it) }
            ?: run {
                val diff = work.resolve("changes.diff")
                val process = ProcessBuilder("git", "diff", "--merge-base", "origin/develop", "--", "compiler/dampfr").directory(projectDir)
                    .redirectOutput(diff).start()
                if (process.waitFor() != 0) throw GradleException("dampfrMutants: git diff against origin/develop failed")
                if (diff.length() == 0L) {
                    println("dampfrMutants: no line of dampfr differs from origin/develop; -PmutantsCrate or -PmutantsFile names what to test")
                    return@doLast
                }
                listOf("--in-diff", diff.path)
            }
        val jobs = providers.gradleProperty("mutantsJobs").getOrElse((Runtime.getRuntime().availableProcessors() / 4).coerceAtLeast(1).toString())
        val temporary = work.resolve("tmp").apply { deleteRecursively(); mkdirs() }
        report.deleteRecursively()
        report.mkdirs()
        // (--minimum-test-timeout: cargo-mutants takes its limit from the run without a mutant, which tests only the
        // mutated crate; each mutant runs the tests of the whole workspace, which take longer, more so with several
        // jobs at once, and a limit of 20 s ended them as timeouts before they failed)
        val command = listOf(mutants.path, "mutants", "--dir", tree.path, "--output", report.path, "--jobs", jobs, "--no-times",
            "--test-workspace=true", "--minimum-test-timeout=120", "--cargo-test-arg=--", "--cargo-test-arg=--include-ignored") + what
        val process = ProcessBuilder(command).directory(tree).redirectErrorStream(true)
        // (the copies of the tree go here, not to /tmp; the test finds dampf's files here)
        process.environment() += mapOf("TMPDIR" to temporary.path, "DAMPFR_REFERENCE" to reference.path, "CARGO_TERM_COLOR" to "never")
        val running = process.start()
        running.inputStream.bufferedReader().forEachLine { println(it) }
        val exit = running.waitFor()
        val results = report.resolve("mutants.out")
        // cargo-mutants: 0 all caught, 2 some missed, 3 some timed out, 4 the tree without a mutant fails its tests
        if (exit !in listOf(0, 2, 3)) throw GradleException("dampfrMutants: cargo-mutants failed (exit $exit); see above")
        println()
        println("dampfrMutants: " + listOf("caught", "missed", "timeout", "unviable").joinToString(", ") { outcome ->
            "${results.resolve("$outcome.txt").takeIf { it.exists() }?.readLines()?.count { it.isNotBlank() } ?: 0} $outcome"
        })
        println("  missed: ${results.resolve("missed.txt")}")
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
    val sources = listOf("frontend", "mir", "asm", "codegen", "emu").map { dampfrWorkspace.dir("$it/src").asFile }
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
