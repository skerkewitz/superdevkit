import java.io.PrintWriter
import java.io.StringWriter
import java.time.Duration
import java.util.spi.ToolProvider

// The superdevkit command (ADR-6F3CJZBY; docs/archive/superdevkit-transition.md, 7.4): init, build and run
// come with M7. It builds the distribution: both launchers in bin/, the jars in java/, dampf's
// headers in include/ (ADR-6F60Z9QJ), installed to the root's build/install/superdevkit.
evaluationDependsOn(":dampf")   // its launcher and headers go into the distribution

plugins {
    application
}

dependencies {
    implementation(project(":dampf"))
    testImplementation(platform("org.junit:junit-bom:5.13.4"))
    testImplementation("org.junit.jupiter:junit-jupiter")
    testRuntimeOnly("org.junit.platform:junit-platform-launcher")
}

tasks.withType<JavaCompile>().configureEach {
    options.encoding = "UTF-8"
    options.release = 25
    options.compilerArgs.addAll(listOf("-Xlint:all", "-Xlint:-serial", "-Werror"))
}

tasks.test {
    useJUnitPlatform()
    workingDir = rootProject.projectDir   // the tests read tools/ and write their files as the compiler's do
    environment("SFX_GOLDEN", System.getenv("SFX_GOLDEN") ?: "")
    inputs.files(rootProject.file("tools/brr_lab.html"), rootProject.file("tools/pixel_lab.html"), rootProject.file("tools/map_lab.html"))
    inputs.files(rootProject.fileTree("examples") { include("catchme/assets/**", "steinschlag/assets/**", "ertuep/assets/**", "*/superdevkit.toml") })
    inputs.files(rootProject.fileTree("tools/lab_test") { include("*.js", "package*.json") })
    dependsOn(tasks.installDist)   // BrrLabTest compares the labs with the installed superdevkit sfx and png
    // DampfrBuildTest builds the examples with the kit's library through dampf and the dampfr Cargo built
    inputs.files(rootProject.fileTree("compiler/dampfr/target/release") { include("dampfr", "dampfr.exe") })
    inputs.files(rootProject.fileTree("examples") { exclude("*/build/**", "studio/*/build/**") }, rootProject.fileTree("lib"))
    filter { isFailOnNoMatchingTests = false }   // `./gradlew test --tests X`: X may be the compiler's
    timeout.set(Duration.ofMinutes(10))
}

application {
    mainClass = "superdevkit.Main"
    applicationName = "superdevkit"
    // dampf runs in the same Java, and finds its headers in the installation's include/
    applicationDefaultJvmArgs = listOf("-Ddampf.include=__APP_HOME__/include")
}

// The stamp of the sources the installation is built from (superdevkit.project.SourceStamp):
// superdevkit compares it with the repository a project builds with, and stops when they differ.
val sourceStamp = tasks.register<JavaExec>("sourceStamp") {
    description = "Writes the SHA-256 of the sources that go into the jars"
    val out = layout.buildDirectory.file("stamp/sources.stamp")
    classpath = sourceSets.main.get().runtimeClasspath
    mainClass = "superdevkit.project.SourceStamp"
    args(rootProject.projectDir.path, out.get().asFile.path)
    inputs.files(rootProject.files("build.gradle.kts", "settings.gradle.kts", "cli/build.gradle.kts", "compiler/dampf/build.gradle.kts"))
    inputs.files(rootProject.fileTree("cli/src/main"), rootProject.fileTree("compiler/dampf/src/main"))
    inputs.files(rootProject.fileTree("compiler/dampfr") { exclude("target/**") })
    inputs.files(rootProject.files("server/Cargo.lock"), rootProject.fileTree("server") { include("game/**", "json/**", "gfx/**", "map/**") })
    outputs.file(out)
}

val onWindows = System.getProperty("os.name").lowercase().startsWith("windows")

distributions {
    main {
        distributionBaseName = "superdevkit"
        contents {
            from(project(":dampf").tasks.named("startScripts")) { into("bin") }
            // dampfr, for a project with compiler = "dampfr" (ADR-6HB5FPXW), where Cargo built it
            from(rootProject.file("compiler/dampfr/target/release")) { into("bin"); include("dampfr", "dampfr.exe") }
            // the studio's asset compiler, for a project with [assets] (ADR-6HCWVW94), where Cargo built it
            from(rootProject.file("server/target/release")) { into("bin"); include("superdevkit-game", "superdevkit-game.exe") }
            // the studio, which `superdevkit studio` starts (ADR-6HEFQG2N): its server, where Cargo built it,
            // and its page, where npm built it
            from(rootProject.file("server/target/release")) { into("bin"); include("superdevkit-studio", "superdevkit-studio.exe") }
            from(rootProject.file("studio/dist")) { into("studio") }
            from(project(":dampf").file("src/main/resources/dampf/include")) { into("include") }
            // the kit, so that the installation is a superdevkit home with all a game needs
            // (ADR-6F60Z9QJ): the library, the tools, the examples, dev/replay.sh (a recording on the SNES side)
            from(rootProject.file("lib")) { into("lib") }
            from(rootProject.file("tools")) { into("tools"); exclude("**/__pycache__/**", "lab_test/**") }
            from(rootProject.file("examples")) { into("examples"); exclude("*/build/**", "studio/*/build/**", "**/__pycache__/**") }
            from(rootProject.file("dev")) {
                into("dev")
                include("replay.sh")
            }
            from(rootProject.file("LICENSE"), rootProject.file("NOTICE"))
            from(sourceStamp)
            // the book as Markdown: its links (/glossary#x, VitePress's) become relative .md links,
            // which work in an editor, on GitHub and for an AI reading the files
            from(rootProject.file("docs/book")) {
                into("docs")
                include("glossary.md", "guide/**", "reference/**", "inside/**")
                eachFile {
                    val up = "../".repeat(sourcePath.count { it == '/' })
                    filter { line ->
                        line.replace(Regex("""\]\(/([a-z0-9/-]+)(#[^)]*)?\)""")) {
                            "](" + up + it.groupValues[1] + ".md" + it.groupValues[2] + ")"
                        }
                    }
                }
            }
            eachFile {   // the jars in java/: lib/ is the kit's library in a release
                if (name.endsWith(".jar") && relativePath.segments.first() == "lib")
                    relativePath = RelativePath(true, "java", *relativePath.segments.drop(1).toTypedArray())
            }
            includeEmptyDirs = false
        }
    }
}

tasks.installDist {
    // skipped without Cargo or npm: then the installation has no dampfr, no superdevkit-game, no studio
    dependsOn(":dampfrBuild", ":studioGameBuild", ":studioServerBuild", ":studioWebBuild")
    destinationDir = rootProject.layout.buildDirectory.dir("install/superdevkit").get().asFile
    // Gradle recognises an earlier installation by its lib/ folder, which is java/ here, and would
    // refuse to install again: the folder is this task's alone, so it is emptied first
    val dir = destinationDir
    doFirst { dir.deleteRecursively() }
}

tasks.jar { archiveBaseName = "superdevkit" }

// The release zip of the system this runs on (ADR-6F60Z9QJ): the installation, a Java runtime cut
// down to the modules the jars use, and raylib for this system and the web. A runtime is cut on
// the system it is for, so GitHub Actions builds each zip there (.github/workflows/release.yml).
val releaseSystem = if (onWindows) "windows" else "linux"
val releaseWork = layout.buildDirectory.dir("release")

val releaseJre = tasks.register("releaseJre") {
    description = "Cuts the Java runtime of a release down to the modules the jars use"
    val jars = files(tasks.jar, configurations.runtimeClasspath)
    val output = releaseWork.map { it.dir("jre") }
    inputs.files(jars)
    inputs.property("java", System.getProperty("java.runtime.version"))
    outputs.dir(output)
    doLast {
        fun tool(name: String, vararg args: String): String {
            val text = StringWriter()
            val writer = PrintWriter(text)
            val status = ToolProvider.findFirst(name).orElseThrow().run(writer, writer, *args)
            writer.flush()
            check(status == 0) { "$name failed:\n$text" }
            return text.toString()
        }
        val out = output.get().asFile
        out.deleteRecursively()   // jlink refuses a folder that exists
        val paths = jars.files.map { it.path }
        val modules = tool("jdeps", "--multi-release", "25", "--ignore-missing-deps", "--print-module-deps",
            "--class-path", paths.joinToString(File.pathSeparator), *paths.toTypedArray()).trim().lines().last()
        tool("jlink", "--add-modules", modules, "--strip-debug", "--no-man-pages", "--no-header-files",
            "--compress=zip-9", "--output", out.path)
    }
}

val releaseRaylib = tasks.register<JavaExec>("releaseRaylib") {
    description = "Fetches the pinned raylib of this system and the web for a release"
    val output = releaseWork.map { it.dir("home") }
    classpath = sourceSets.main.get().runtimeClasspath
    mainClass = "superdevkit.project.Raylib"
    args(output.get().asFile.path, if (releaseSystem == "windows") "win64" else "linux", "web")
    outputs.dir(output)
}

tasks.register<Zip>("releaseZip") {
    group = "distribution"
    description = "Writes build/release/superdevkit-<version>-<system>-x64.zip for this system"
    destinationDirectory = rootProject.layout.buildDirectory.dir("release")
    archiveFileName = "superdevkit-$version-$releaseSystem-x64.zip"
    useFileSystemPermissions()   // Gradle would drop the launchers' and the runtime's executable bits
    val text = "$version\n"
    into("superdevkit-$version") {
        from(tasks.installDist)
        from(releaseJre) { into("jre") }
        from(releaseRaylib)
        from(resources.text.fromString(text)) { rename { "VERSION" } }
    }
    val arch = System.getProperty("os.arch")
    // every zip has dampfr (ADR-6HB5FPXW, ADR-6HBAH9FZ), the studio's asset compiler (ADR-6HCWVW94) and the
    // studio, its server and its page (ADR-6HEFQG2N)
    val exe = if (onWindows) ".exe" else ""
    val dampfr = rootProject.layout.buildDirectory.file("install/superdevkit/bin/dampfr$exe").get().asFile
    val game = rootProject.layout.buildDirectory.file("install/superdevkit/bin/superdevkit-game$exe").get().asFile
    val studio = rootProject.layout.buildDirectory.file("install/superdevkit/bin/superdevkit-studio$exe").get().asFile
    val page = rootProject.layout.buildDirectory.file("install/superdevkit/studio/index.html").get().asFile
    doFirst {
        check(arch == "amd64") { "a release is for x64, this machine is $arch" }
        check(dampfr.isFile) { "a release has dampfr, and Cargo did not build it: install Rust (rustup)" }
        check(game.isFile) { "a release has superdevkit-game, and Cargo did not build it: install Rust (rustup)" }
        check(studio.isFile) { "a release has superdevkit-studio, and Cargo did not build it: install Rust (rustup)" }
        check(page.isFile) { "a release has the studio's page, and npm did not build it: install Node.js" }
    }
}
