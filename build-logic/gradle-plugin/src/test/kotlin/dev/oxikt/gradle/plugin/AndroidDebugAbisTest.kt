package dev.oxikt.gradle.plugin

import dev.oxikt.gradle.plugin.dsl.CargoExtension
import dev.oxikt.gradle.plugin.dsl.UniffiExtension
import dev.oxikt.gradle.plugin.model.BuildTarget
import dev.oxikt.gradle.plugin.tasks.MergeLibrariesTask
import kotlin.io.path.createDirectories
import kotlin.io.path.writeText
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertTrue
import org.gradle.api.Project
import org.gradle.api.ProjectConfigurationException
import org.gradle.api.internal.project.ProjectInternal
import org.gradle.testfixtures.ProjectBuilder
import org.jetbrains.kotlin.gradle.dsl.KotlinMultiplatformExtension
import org.junit.Rule
import org.junit.rules.TemporaryFolder

class AndroidDebugAbisTest {
    @get:Rule
    val temporaryFolder = TemporaryFolder()

    @Test
    fun `android debug ABIs set after the android target are used`() {
        val project = newProject()
        project.kotlinExtension.jvm("android")
        project.cargoExtension.androidDebugAbis.add("x86_64")
        (project as ProjectInternal).evaluate()

        assertTrue(Tasks.cargoBuild(BuildTarget.RustTarget.X64Android, release = false) in project.tasks.names)
        assertFalse(Tasks.cargoBuild(BuildTarget.RustTarget.Aarch64Android, release = false) in project.tasks.names)
        assertFalse(Tasks.cargoBuild(BuildTarget.RustTarget.ArmV7Android, release = false) in project.tasks.names)

        val merge = project.tasks.getByName(Tasks.MERGE_ANDROID_JNI_LIBS) as MergeLibrariesTask
        assertEquals(listOf("x86_64"), merge.libraries.get().map { it.directoryName.get() })
    }

    @Test
    fun `the android debug ABIs can't be changed after the project is evaluated`() {
        val project = newProject()
        project.kotlinExtension.jvm("android")
        project.afterEvaluate { project.cargoExtension.androidDebugAbis.add("x86_64") }

        val exception = assertFailsWith<ProjectConfigurationException> {
            (project as ProjectInternal).evaluate()
        }

        val causes = generateSequence<Throwable>(exception) { it.cause }.toList()
        assertTrue(causes.any { "final" in it.message.orEmpty() })
    }

    @Test
    fun `an android target declared after the project is evaluated fails`() {
        val project = newProject()
        project.afterEvaluate { project.kotlinExtension.jvm("android") }

        val exception = assertFailsWith<ProjectConfigurationException> {
            (project as ProjectInternal).evaluate()
        }

        val causes = generateSequence<Throwable>(exception) { it.cause }.toList()
        assertTrue(causes.any { "must be declared before the project is evaluated" in it.message.orEmpty() })
    }

    private fun newProject(): Project {
        val root = temporaryFolder.root.toPath()
        root.resolve("Cargo.toml").writeText(
            """
            [package]
            name = "sample"
            version = "0.1.0"
            """.trimIndent()
        )
        root.resolve("src").createDirectories().resolve("lib.rs").writeText("")
        root.resolve("gradle.properties").writeText("kotlin.mpp.enableCInteropCommonization=true\n")

        val project = ProjectBuilder.builder().withProjectDir(root.toFile()).build()
        project.pluginManager.apply("org.jetbrains.kotlin.multiplatform")
        project.pluginManager.apply("dev.oxikt.gradle.plugin")
        project.extensions.getByType(UniffiExtension::class.java).generateFromLibrary()
        return project
    }

    private val Project.kotlinExtension: KotlinMultiplatformExtension
        get() = extensions.getByType(KotlinMultiplatformExtension::class.java)

    private val Project.cargoExtension: CargoExtension
        get() = extensions.getByType(CargoExtension::class.java)
}
