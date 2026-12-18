import java.util.concurrent.Executors

// superdevkit studio in Gradle: the server's tests and clippy (server/, Rust), the comparison of its sound,
// level and picture converters with the build's, and the page's type check, build and tests (studio/, React with Vite), all in
// `check`. The root build file applies this one, so
// paths here start at the repository's top. Each task is skipped on a machine without Cargo or npm; in CI
// (GitHub sets CI=true) that is an error, as for dampfr's tasks (compiler/dampfr/gates.gradle.kts).

val studioServer = layout.projectDirectory.dir("server")
val studioWeb = layout.projectDirectory.dir("studio")
val studioInCi = providers.environmentVariable("CI").getOrElse("") !in listOf("", "false")

/** Whether `command --version` runs in `dir`; in CI its absence is an error. */
fun studioToolAvailable(dir: Directory, vararg command: String): Boolean {
    val found = runCatching {
        ProcessBuilder(*command, "--version").directory(dir.asFile).redirectErrorStream(true)
            .redirectOutput(ProcessBuilder.Redirect.DISCARD).start().waitFor() == 0
    }.getOrDefault(false)
    if (!found && studioInCi) {
        val problem = "`${command.joinToString(" ")} --version` does not run, and in CI (CI is set) the studio's tasks may not be skipped"
        logger.error(problem)
        throw GradleException(problem)
    }
    return found
}

/** Runs a command in `dir`, all it prints in `log`; its exit code. */
fun studioRun(dir: Directory, log: File, vararg command: String): Int {
    log.parentFile.mkdirs()
    val process = ProcessBuilder(*command).directory(dir.asFile).redirectErrorStream(true)
        .redirectOutput(ProcessBuilder.Redirect.appendTo(log))
    process.environment()["CARGO_TERM_COLOR"] = "never"
    process.environment()["NO_COLOR"] = "1"
    return process.start().waitFor()
}

fun failWithLog(task: String, log: File, what: String): Nothing {
    log.readLines().forEach { println(it) }
    throw GradleException("$task: $what failed; see above")
}

val studioServerSources = fileTree(studioServer) { exclude("target/**") }

// the Rust of server/rust-toolchain.toml, "" without one
val studioRustVersion = provider {
    runCatching {
        ProcessBuilder("rustc", "--version").directory(studioServer.asFile).start()
            .inputStream.bufferedReader().readText().split(" ")[1]
    }.getOrDefault("")
}

// superdevkit-game, the studio's asset compiler (server/game): superdevkit build runs it for a project with
// [assets], and the installation has it in bin/ (cli/build.gradle.kts), as it has dampfr
tasks.register("studioGameBuild") {
    group = "build"
    description = "Builds the studio's asset compiler, superdevkit-game (cargo build --release)"
    val log = layout.buildDirectory.file("studioGameBuild/output.txt")
    inputs.files(fileTree(studioServer) { include("game/**", "json/**", "gfx/**", "map/**", "Cargo.toml", "Cargo.lock", "rust-toolchain.toml") })
    val exe = if (System.getProperty("os.name").lowercase().startsWith("windows")) ".exe" else ""
    outputs.file(studioServer.file("target/release/superdevkit-game$exe"))
    outputs.file(log)
    onlyIf { studioToolAvailable(studioServer, "cargo") }
    doLast {
        val out = log.get().asFile.also { it.delete() }
        if (studioRun(studioServer, out, "cargo", "build", "--release", "-p", "superdevkit-game") != 0) failWithLog(name, out, "cargo build")
    }
}

// superdevkit-studio, the server, which `superdevkit studio` starts: the installation has it in bin/ and the
// page in studio/ (cli/build.gradle.kts), so that a release starts the studio (ADR-6HEFQG2N)
tasks.register("studioServerBuild") {
    group = "build"
    description = "Builds the studio's server, superdevkit-studio (cargo build --release)"
    val log = layout.buildDirectory.file("studioServerBuild/output.txt")
    inputs.files(studioServerSources)
    val exe = if (System.getProperty("os.name").lowercase().startsWith("windows")) ".exe" else ""
    outputs.file(studioServer.file("target/release/superdevkit-studio$exe"))
    outputs.file(log)
    onlyIf { studioToolAvailable(studioServer, "cargo") }
    doLast {
        val out = log.get().asFile.also { it.delete() }
        if (studioRun(studioServer, out, "cargo", "build", "--release", "-p", "superdevkit-studio") != 0) failWithLog(name, out, "cargo build")
    }
}

val studioServerTest = tasks.register("studioServerTest") {
    group = "verification"
    description = "Runs the studio server's tests (cargo test in server/)"
    val log = layout.buildDirectory.file("studioServerTest/output.txt")
    inputs.files(studioServerSources)
    inputs.property("rust", studioRustVersion)
    outputs.file(log)
    onlyIf { studioToolAvailable(studioServer, "cargo") }
    doLast {
        val out = log.get().asFile.also { it.delete() }
        if (studioRun(studioServer, out, "cargo", "test", "--no-fail-fast") != 0) failWithLog(name, out, "cargo test")
        val passed = out.readLines().count { it.startsWith("test ") && it.endsWith(" ok") }
        println("studioServerTest: $passed tests passed")
    }
}

// clippy as for dampfr: a warning fails the build in CI and with the pinned Rust, and is only printed with another
val studioServerClippy = tasks.register("studioServerClippy") {
    group = "verification"
    description = "Checks the studio server's code with clippy"
    val log = layout.buildDirectory.file("studioServerClippy/output.txt")
    inputs.files(studioServerSources)
    inputs.property("rust", studioRustVersion)
    inputs.property("ci", studioInCi)
    outputs.file(log)
    onlyIf { studioToolAvailable(studioServer, "cargo", "clippy") }
    doLast {
        val pinned = Regex("channel = \"(.*)\"").find(studioServer.file("rust-toolchain.toml").asFile.readText())!!.groupValues[1]
        val version = studioRustVersion.get()
        val strict = studioInCi || version == pinned
        val out = log.get().asFile.also { it.delete() }
        val exit = studioRun(studioServer, out, "cargo", "clippy", "--all-targets",
            *(if (strict) arrayOf("--", "-D", "warnings") else arrayOf()))
        val lines = out.readLines()
        if (exit != 0) failWithLog(name, out, "clippy")
        if (lines.any { it.startsWith("warning") }) {
            lines.forEach { println(it) }
            println("studioServerClippy: Rust $version is not the $pinned of rust-toolchain.toml, so these warnings do not fail the build")
        } else {
            println("studioServerClippy: no warnings (Rust $version)")
        }
    }
}

val studioWebSources = fileTree(studioWeb) { exclude("node_modules/**", "dist/**") }

// npm is npm.cmd on Windows, which a process started without a shell does not find by its bare name
val npm = if (System.getProperty("os.name").lowercase().startsWith("windows")) arrayOf("cmd", "/c", "npm") else arrayOf("npm")

// the page: npm ci when the lock file is newer than what is installed, then the type check and the build
// (npm run build: tsc and vite build, into studio/dist, which the server serves and the installation copies)
val studioWebBuild = tasks.register("studioWebBuild") {
    group = "build"
    description = "Type-checks and builds the studio's page (studio/: npm ci, npm run build)"
    val log = layout.buildDirectory.file("studioWebBuild/output.txt")
    inputs.files(studioWebSources)
    outputs.file(log)
    outputs.dir(studioWeb.dir("dist"))
    onlyIf { studioToolAvailable(studioWeb, *npm) }
    doLast {
        val out = log.get().asFile.also { it.delete() }
        val installed = studioWeb.file("node_modules/.package-lock.json").asFile
        if (!installed.exists() || installed.lastModified() < studioWeb.file("package-lock.json").asFile.lastModified()) {
            if (studioRun(studioWeb, out, *npm, "ci", "--no-audit", "--no-fund") != 0) failWithLog(name, out, "npm ci")
        }
        if (studioRun(studioWeb, out, *npm, "run", "build") != 0) failWithLog(name, out, "npm run build")
        println("studioWebBuild: built studio/dist")
    }
}

// and its tests (vitest)
val studioWebCheck = tasks.register("studioWebCheck") {
    group = "verification"
    description = "Tests the studio's page (studio/: npm test), after its type check and build"
    val log = layout.buildDirectory.file("studioWebCheck/output.txt")
    dependsOn(studioWebBuild)
    inputs.files(studioWebSources)
    outputs.file(log)
    onlyIf { studioToolAvailable(studioWeb, *npm) }
    doLast {
        val out = log.get().asFile.also { it.delete() }
        if (studioRun(studioWeb, out, *npm, "test") != 0) failWithLog(name, out, "npm test")
        val tests = Regex("Tests\\s+(\\d+) passed").findAll(out.readText()).lastOrNull()?.groupValues?.get(1) ?: "?"
        println("studioWebCheck: $tests tests passed")
    }
}

/**
 * A converter of the studio's (Rust, the crate `crate`) against the build's (Java, `superdevkit COMMAND`):
 * both run on every file of `cases` that ends in `suffix`, each in its own folder of build/TASK with the same
 * arguments, so the paths in the messages are the same too: each list of `lines`, with FILE for the file (its
 * key names the folder; "" for one list alone). What they print and the files they write must be the same.
 * The runs go in parallel, since each of the Java's starts a JVM. `java` is what the Java runs on the
 * command's classes, `superdevkit.Main COMMAND` or a source file; `example`, when given, is the crate's
 * example that stands for the Rust where the kit has no program.
 */
fun registerConverterDiff(task: String, what: String, crate: String, java: List<String>, cases: ConfigurableFileTree, suffix: String,
    lines: Map<String, List<String>>, example: String? = null) =
    tasks.register(task) {
        group = "verification"
        description = "Compares the studio's $what (Rust) with the build's (Java)"
        val javaClasses = files("cli/build/classes/java/main", "cli/build/resources/main",
            "compiler/dampf/build/classes/java/main", "compiler/dampf/build/resources/main")
        val results = layout.buildDirectory.dir(task)
        inputs.files(studioServerSources, cases, javaClasses)
        inputs.property("rust", studioRustVersion)
        outputs.dir(results)
        dependsOn(":cli:classes", ":dampf:classes")
        onlyIf { studioToolAvailable(studioServer, "cargo") }
        doLast {
            val out = results.get().asFile.also { it.deleteRecursively(); it.mkdirs() }
            val log = out.resolve("cargo.txt")
            val build = listOf("cargo", "build", "-p", crate) + (if (example == null) listOf() else listOf("--example", example))
            if (studioRun(studioServer, log, *build.toTypedArray()) != 0) failWithLog(task, log, "cargo build")
            val rust = studioServer.file(if (example == null) "target/debug/$crate" else "target/debug/examples/$example").asFile.path
            val javaLine = listOf(File(System.getProperty("java.home"), "bin/java").path, "-cp", javaClasses.asPath) + java
            val files = cases.files.filter { it.name.endsWith(suffix) }.sortedBy { it.path }
            /** One file with one list of arguments: null when both converters agree, else what each printed. */
            fun compare(file: File, label: String, arguments: List<String>): String? {
                val case = file.relativeTo(layout.projectDirectory.asFile).path.replace(File.separatorChar, '_').removeSuffix(suffix) +
                    (if (label.isEmpty()) "" else "_$label")
                fun run(side: String, line: List<String>): String {
                    val dir = out.resolve(side).resolve(case).also { it.mkdirs() }
                    val p = ProcessBuilder(line + arguments.map { if (it == "FILE") file.path else it }).directory(dir)
                        .redirectErrorStream(true).start()
                    val text = p.inputStream.bufferedReader().readText()
                    return "$text(exit ${p.waitFor()})\n"
                }
                val j = run("java", javaLine)
                val r = run("rust", listOf(rust))
                val jDir = out.resolve("java/$case/gen")
                val rDir = out.resolve("rust/$case/gen")
                val written: Set<String> = (jDir.list().orEmpty().toList() + rDir.list().orEmpty().toList()).toSortedSet()
                val sameFiles = written.all { f: String ->
                    val a = jDir.resolve(f)
                    val b = rDir.resolve(f)
                    a.isFile && b.isFile && a.readBytes().contentEquals(b.readBytes())
                }
                return if (j == r && sameFiles) null
                    else "$case:\n  Java:\n${j.prependIndent("    ")}\n  Rust:\n${r.prependIndent("    ")}"
            }
            val pool = Executors.newFixedThreadPool(Runtime.getRuntime().availableProcessors())
            val runs = try {
                files.flatMap { file -> lines.map { (label, arguments) -> pool.submit<String?> { compare(file, label, arguments) } } }
                    .map { it.get() }
            } finally {
                pool.shutdown()
            }
            val different = runs.filterNotNull()
            different.forEach { println(it) }
            if (different.isNotEmpty()) {
                throw GradleException("$task: the converters differ for ${different.joinToString { it.substringBefore(":\n") }}; results in $out")
            }
            println("$task: ${files.size} files, ${runs.size} runs, the same in both converters")
        }
    }

// The sound converter (server/sfx): every example's sfx.json and the files with mistakes in server/sfx/tests/errors.
val studioSfxDiff = registerConverterDiff("studioSfxDiff", "sound converter", "superdevkit-sfx", listOf("superdevkit.Main", "sfx"),
    fileTree(layout.projectDirectory) { include("examples/*/assets/sfx/**", "server/sfx/tests/errors/**") }, ".json",
    mapOf("" to listOf("FILE", "sfx", "gen")))

// The level converter (server/map): every example's level files and the cases in server/map/tests/cases.
val studioMapDiff = registerConverterDiff("studioMapDiff", "level converter", "superdevkit-map", listOf("superdevkit.Main", "map"),
    fileTree(layout.projectDirectory) { include("examples/**/assets/**", "server/map/tests/cases/**") }, ".map.json",
    mapOf("" to listOf("FILE", "pub", "gen")))

// The picture converter (server/gfx): every picture of the examples and of dev/, the level converter's and the
// cases in server/gfx/tests/cases, in every mode, and in mode 7 also from CGRAM colour 129 on.
val studioPngDiff = registerConverterDiff("studioPngDiff", "picture converter", "superdevkit-gfx", listOf("superdevkit.Main", "png"),
    fileTree(layout.projectDirectory) {
        include("examples/**/*.png", "dev/**/*.png", "server/map/tests/cases/**", "server/gfx/tests/cases/**")
        exclude("**/build/**")
    }, ".png",
    listOf("tiles", "tiles2", "tiles8", "palette", "mode7").associateWith { listOf(it, "FILE", "pic", "gen") } +
        mapOf("mode7-129" to listOf("mode7", "FILE", "pic", "gen", "129")))

// Krautrecker's songs (server/sfx/src/krautrecker.rs): the zips of the examples and of dev/ and the cases in
// server/sfx/tests/music/cases, alone and as the second of three tracks before the check's song. The kit has no
// command for them alone, so a source file of Java and an example of the crate stand for the build's music step.
val studioMusicDiff = registerConverterDiff("studioMusicDiff", "songs of Krautrecker's", "superdevkit-sfx",
    listOf(studioServer.file("sfx/tests/music/Music.java").asFile.path),
    fileTree(layout.projectDirectory) {
        include("examples/**/*.zip", "dev/**/*.zip", "server/sfx/tests/music/cases/**")
        exclude("**/build/**")
    }, ".zip",
    mapOf("alone" to listOf("FILE", "gen"),
        "with" to listOf("assets/title.ogg", "FILE", layout.projectDirectory.file("dev/music_check/assets/sprite_run.zip").asFile.path, "gen")),
    example = "music")

// superdevkit.toml (server/project): every project file of the examples and of dev/ and the cases in
// server/project/tests/cases, read with no installation and with the repository standing for one (the kit's
// version check, where the programs are found). A source file of Java and an example of the crate print all the
// command reads of a project and its kit.
val studioProjectDiff = registerConverterDiff("studioProjectDiff", "project files", "superdevkit-project",
    listOf(studioServer.file("project/tests/read/Read.java").asFile.path),
    fileTree(layout.projectDirectory) {
        include("examples/**/superdevkit.toml", "dev/**/superdevkit.toml", "server/project/tests/cases/**")
        exclude("**/build/**")
    }, "superdevkit.toml",
    mapOf("alone" to listOf("FILE", version.toString()),
        "installed" to listOf("FILE", version.toString(), layout.projectDirectory.asFile.path)),
    example = "read")

// part of `check`, and so of every build (the root project has no `check`: the subprojects' carry them)
subprojects {
    plugins.withId("java") {
        tasks.named("check") { dependsOn(studioServerTest, studioServerClippy, studioWebCheck, studioSfxDiff, studioMapDiff, studioPngDiff, studioMusicDiff, studioProjectDiff) }
    }
}
