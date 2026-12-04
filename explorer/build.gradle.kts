// The dampf explorer: a local web UI with C on the left and the assembly dampf writes on the
// right, plus a few toggles (backend, inlined code kept, hide directives/comments, line map).
// A small Java HTTP server in jdk.httpserver that hands the source to dampf's Compiler API and
// returns the assembly as JSON. Built so a future adapter can speak the Compiler Explorer
// (godbolt) protocol: the compile step takes source and options and returns asm + diagnostics.

plugins {
    application
}

dependencies {
    implementation(project(":compiler"))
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
    workingDir = rootProject.projectDir
    filter { isFailOnNoMatchingTests = false }
}

application {
    mainClass = "superdevkit.explorer.Main"
    applicationName = "dampf-explorer"
    // dampf's headers live next to the installed launcher, as in the compiler and cli modules
    applicationDefaultJvmArgs = listOf("-Ddampf.include=__APP_HOME__/include")
}

tasks.jar { archiveBaseName = "dampf-explorer" }
