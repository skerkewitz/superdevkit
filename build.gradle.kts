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

// rust-mir/: the Rust port of dampf's MIR interpreter (Track C). Cross-checks the Rust
// implementation against Java's MirRunner on every exec test; a divergence fails the build.
// Skipped on machines without Rust so Java-only builds stay green.
val rustMirDiff = tasks.register<Exec>("rustMirDiff") {
    group = "verification"
    description = "Run the Rust MIR interpreter and Java's MIR interpreter on every exec/*.c; " +
            "fail on any bit-level divergence of the final global values."
    workingDir = file("rust-mir")
    commandLine("sh", "scripts/diff.sh")
    dependsOn(":compiler:compileJava", ":compiler:processResources")
    onlyIf { cargoAvailable() }
    inputs.dir("rust-mir/src")
    inputs.dir("rust-mir/java-side")
    inputs.dir("rust-mir/scripts")
    inputs.dir("compiler/src/test/resources/exec")
}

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
        tasks.named("check") { dependsOn(rustMirDiff) }
    }
}
