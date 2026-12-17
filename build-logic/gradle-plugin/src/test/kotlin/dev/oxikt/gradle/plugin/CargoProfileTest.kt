package dev.oxikt.gradle.plugin

import dev.oxikt.gradle.plugin.dsl.CargoExtension
import dev.oxikt.gradle.plugin.dsl.CargoProfile
import dev.oxikt.gradle.plugin.dsl.UniffiExtension
import dev.oxikt.gradle.plugin.model.BuildTarget
import dev.oxikt.gradle.plugin.model.RustHost
import dev.oxikt.gradle.plugin.tasks.BuildBindingsTask
import dev.oxikt.gradle.plugin.tasks.CargoBuildTask
import dev.oxikt.gradle.plugin.tasks.GenerateDefFileTask
import dev.oxikt.gradle.plugin.tasks.MergeLibrariesTask
import kotlin.io.path.createDirectories
import kotlin.io.path.writeText
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertTrue
import org.gradle.api.GradleException
import org.gradle.api.Project
import org.gradle.api.ProjectConfigurationException
import org.gradle.api.Task
import org.gradle.api.internal.project.ProjectInternal
import org.gradle.testfixtures.ProjectBuilder
import org.jetbrains.kotlin.gradle.dsl.KotlinMultiplatformExtension
import org.junit.Rule
import org.junit.rules.TemporaryFolder

class CargoProfileTest {
    @get:Rule
    val temporaryFolder = TemporaryFolder()

    @Test
    fun `default profile is dev, the host library is built in the debug directory for jvm and bindings`() {
        val project = newProject()
        (project as ProjectInternal).evaluate()

        val host = BuildTarget.RustTarget.forCurrentPlatform
        val hostBuild = project.cargoBuild(host, release = false)
        val merge = project.tasks.getByName(Tasks.MERGE_JVM_RESOURCES) as MergeLibrariesTask
        val bindings = project.tasks.getByName(Tasks.BUILD_BINDINGS) as BuildBindingsTask

        assertEquals(listOf(hostBuild), merge.cargoBuilds())
        assertFalse(hostBuild.release.get())
        assertEquals(
            hostBuild.cargoTargetDirectory.get().asFile.resolve("${host.rustTriple}/debug"),
            hostBuild.cargoOutputDirectory.get().asFile,
        )
        assertEquals(hostBuild.dynamicLibraryFile.get().asFile, bindings.libraryFile.get().asFile)
    }

    @Test
    fun `release profile builds the host library in the release directory, shared by jvm and bindings`() {
        val project = newProject()
        project.cargoExtension.profile.set(CargoProfile.Release)
        (project as ProjectInternal).evaluate()

        val host = BuildTarget.RustTarget.forCurrentPlatform
        val hostBuild = project.cargoBuild(host, release = false)
        val merge = project.tasks.getByName(Tasks.MERGE_JVM_RESOURCES) as MergeLibrariesTask
        val bindings = project.tasks.getByName(Tasks.BUILD_BINDINGS) as BuildBindingsTask

        assertEquals(listOf(hostBuild), merge.cargoBuilds())
        assertTrue(hostBuild.release.get())
        assertEquals(
            hostBuild.cargoTargetDirectory.get().asFile.resolve("${host.rustTriple}/release"),
            hostBuild.cargoOutputDirectory.get().asFile,
        )
        assertEquals(
            listOf(hostBuild.dynamicLibraryFile.get().asFile),
            merge.libraries.get().flatMap { it.files.files },
        )
        assertEquals(hostBuild.dynamicLibraryFile.get().asFile, bindings.libraryFile.get().asFile)

        if (RustHost.Platform.MacOS.isCurrent) {
            val macos = BuildTarget.RustTarget.Aarch64AppleDarwin
            val macosBuild = project.cargoBuild(macos, release = false)
            val defFile = project.tasks.getByName(Tasks.generateDefFile(BuildTarget.MacosArm64)) as GenerateDefFileTask
            assertEquals(macosBuild.staticLibraryFile.get().asFile, defFile.staticLibrary.get().asFile)
            assertEquals(
                macosBuild.cargoTargetDirectory.get().asFile.resolve("${macos.rustTriple}/release"),
                defFile.staticLibrary.get().asFile.parentFile,
            )
        }
    }

    @Test
    fun `prebuilt libraries are taken from the release directory of the profile`() {
        val project = newProject()
        project.cargoExtension.prebuiltLibraries.set(project.layout.projectDirectory.dir("prebuilt"))
        project.cargoExtension.profile.set(CargoProfile.Release)
        (project as ProjectInternal).evaluate()

        fun prebuilt(target: BuildTarget.RustTarget, file: String) =
            project.projectDir.resolve("prebuilt/${target.rustTriple}/release/$file")

        val host = BuildTarget.RustTarget.forCurrentPlatform
        val hostLibrary = prebuilt(host, host.dynamicLibraryName("sample")!!)

        val merge = project.tasks.getByName(Tasks.MERGE_JVM_RESOURCES) as MergeLibrariesTask
        assertEquals(listOf(hostLibrary), merge.libraries.get().flatMap { it.files.files })
        assertEquals(emptyList(), merge.cargoBuilds())

        val bindings = project.tasks.getByName(Tasks.BUILD_BINDINGS) as BuildBindingsTask
        assertEquals(hostLibrary, bindings.libraryFile.get().asFile)
        assertEquals(emptyList(), bindings.cargoBuilds())
    }

    @Test
    fun `release build flag builds every jvm target in release, bindings keep the dev host library`() {
        val project = newProject(releaseBuild = true)
        (project as ProjectInternal).evaluate()

        val merge = project.tasks.getByName(Tasks.MERGE_JVM_RESOURCES) as MergeLibrariesTask
        val jvmBuilds = merge.cargoBuilds()
        assertEquals(
            BuildTarget.Jvm.rustTargets(release = true).map { Tasks.cargoBuild(it, release = true) }.sorted(),
            jvmBuilds.map { it.name }.sorted(),
        )
        assertTrue(jvmBuilds.all { it.release.get() })

        val host = BuildTarget.RustTarget.forCurrentPlatform
        val hostBuild = project.cargoBuild(host, release = false)
        val bindings = project.tasks.getByName(Tasks.BUILD_BINDINGS) as BuildBindingsTask
        assertEquals(listOf(hostBuild), bindings.cargoBuilds())
        assertFalse(hostBuild.release.get())
        assertEquals(hostBuild.dynamicLibraryFile.get().asFile, bindings.libraryFile.get().asFile)
    }

    @Test
    fun `release build flag can't be combined with the dev profile`() {
        val project = newProject(releaseBuild = true)
        project.cargoExtension.profile.set(CargoProfile.Dev)

        val exception = assertFailsWith<ProjectConfigurationException> {
            (project as ProjectInternal).evaluate()
        }

        val causes = generateSequence<Throwable>(exception) { it.cause }.toList()
        assertTrue(
            causes.any { it is GradleException && "can't be combined with -PreleaseBuild=true" in it.message.orEmpty() }
        )
    }

    @Test
    fun `the profile can't be changed after the release build check`() {
        val project = newProject(releaseBuild = true)
        project.afterEvaluate { project.cargoExtension.profile.set(CargoProfile.Dev) }

        val exception = assertFailsWith<ProjectConfigurationException> {
            (project as ProjectInternal).evaluate()
        }

        val causes = generateSequence<Throwable>(exception) { it.cause }.toList()
        assertTrue(causes.any { "final" in it.message.orEmpty() })
    }

    private fun newProject(releaseBuild: Boolean = false): Project {
        val root = temporaryFolder.root.toPath()
        root.resolve("Cargo.toml").writeText(
            """
            [package]
            name = "sample"
            version = "0.1.0"
            """.trimIndent()
        )
        root.resolve("src").createDirectories().resolve("lib.rs").writeText("")
        val releaseFlag = if (releaseBuild) "releaseBuild=true\n" else ""
        root.resolve("gradle.properties").writeText("${releaseFlag}kotlin.mpp.enableCInteropCommonization=true\n")

        val project = ProjectBuilder.builder().withProjectDir(root.toFile()).build()
        project.pluginManager.apply("org.jetbrains.kotlin.multiplatform")
        project.pluginManager.apply("dev.oxikt.gradle.plugin")
        project.extensions.getByType(UniffiExtension::class.java).generateFromLibrary()
        project.extensions.getByType(KotlinMultiplatformExtension::class.java).apply {
            jvm()
            if (RustHost.Platform.MacOS.isCurrent) macosArm64()
        }
        return project
    }

    private val Project.cargoExtension: CargoExtension
        get() = extensions.getByType(CargoExtension::class.java)

    private fun Project.cargoBuild(target: BuildTarget.RustTarget, release: Boolean) =
        tasks.getByName(Tasks.cargoBuild(target, release)) as CargoBuildTask

    private fun Task.cargoBuilds() = taskDependencies.getDependencies(this).filterIsInstance<CargoBuildTask>()
}
