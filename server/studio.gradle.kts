// superdevkit studio in Gradle: the server's tests and clippy (server/, Rust) and the page's type check,
// build and tests (studio/, React with Vite), all in `check`. The root build file applies this one, so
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

// the page: npm ci when the lock file is newer than what is installed, then the type check and the build
// (npm run build: tsc and vite build, into studio/dist, which the server serves) and the tests (vitest)
val studioWebCheck = tasks.register("studioWebCheck") {
    group = "verification"
    description = "Type-checks, builds and tests the studio's page (studio/: npm ci, npm run build, npm test)"
    val log = layout.buildDirectory.file("studioWebCheck/output.txt")
    inputs.files(studioWebSources)
    outputs.file(log)
    outputs.dir(studioWeb.dir("dist"))
    onlyIf { studioToolAvailable(studioWeb, "npm") }
    doLast {
        val out = log.get().asFile.also { it.delete() }
        val installed = studioWeb.file("node_modules/.package-lock.json").asFile
        if (!installed.exists() || installed.lastModified() < studioWeb.file("package-lock.json").asFile.lastModified()) {
            if (studioRun(studioWeb, out, "npm", "ci", "--no-audit", "--no-fund") != 0) failWithLog(name, out, "npm ci")
        }
        if (studioRun(studioWeb, out, "npm", "run", "build") != 0) failWithLog(name, out, "npm run build")
        if (studioRun(studioWeb, out, "npm", "test") != 0) failWithLog(name, out, "npm test")
        val tests = Regex("Tests\\s+(\\d+) passed").findAll(out.readText()).lastOrNull()?.groupValues?.get(1) ?: "?"
        println("studioWebCheck: built studio/dist, $tests tests passed")
    }
}

// part of `check`, and so of every build (the root project has no `check`: the subprojects' carry them)
subprojects {
    plugins.withId("java") {
        tasks.named("check") { dependsOn(studioServerTest, studioServerClippy, studioWebCheck) }
    }
}
