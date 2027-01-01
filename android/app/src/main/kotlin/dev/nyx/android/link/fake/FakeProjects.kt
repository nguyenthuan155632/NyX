package dev.nyx.android.link.fake

import dev.nyx.android.link.ProjectFolder
import dev.nyx.android.link.Projects

/** The folders with projects of a Mac that has no disk: there are a few to add, and everything else is missing. */
class FakeProjects {
    private val added = mutableListOf<String>()

    /** What is offered without being open. */
    val folders: List<String> get() = (listOf(CONFIGURED) + added).flatMap { parent -> disk.getValue(parent).orEmpty().map { "$parent/$it" } }

    fun all() = Projects(listOf(told(CONFIGURED, ProjectFolder.CONFIG)) + added.map { told(it, ProjectFolder.PHONE) })

    fun add(path: String): Projects {
        val whole = path.trim().let { if (it.length > 1) it.trimEnd('/') else it }
        when {
            whole.isEmpty() -> error("write the path of a folder, such as ~/workspaces")
            whole != "~" && !whole.startsWith("~/") && !whole.startsWith("/") -> error("write the whole path: it begins with ~/ or with /")
            whole !in disk -> error("there is no such folder on the Mac, and NyX does not make one")
            whole == CONFIGURED || whole in added -> error("this folder is in the list already")
        }
        added += whole
        return all()
    }

    fun remove(id: String): Projects {
        if (id == idOf(CONFIGURED)) error("this folder is in the config file of NyX: take it out there, on the Mac")
        if (!added.removeAll { idOf(it) == id }) error("this folder is not in the list any more")
        return all()
    }

    private fun told(path: String, from: String): ProjectFolder {
        val inside = disk.getValue(path)
        val why = if (inside == null) "NyX may not look into this folder: the settings of macOS or of the folder do not let it." else null
        return ProjectFolder(idOf(path), path, from, inside?.size, why)
    }

    private fun idOf(path: String) = "projects ${path.hashCode()}"

    private companion object {
        /** What the config file of this Mac names. */
        const val CONFIGURED = "~/code"

        /** What there is, with what is in each. Nobody may look into one without a list. */
        val disk = mapOf(
            CONFIGURED to listOf("api-server", "infra", "web"),
            "~/workspaces" to listOf(
                "atlas", "atlas-docs", "billing", "billing-web", "blog", "budget", "campaigns", "checkout", "cms", "dashboards",
                "design-system", "editor", "email-templates", "events", "experiments", "feature-flags", "gateway", "graph", "handbook",
                "icons", "image-worker", "inventory", "landing-page", "ledger", "mobile", "notes", "notifier", "orders", "payments",
                "playground", "reports", "search", "session", "shipping", "sign-in", "status-page", "storefront", "translations",
                "vouchers", "warehouse",
            ),
            "~/Documents" to null,
            "~/empty" to emptyList(),
        )
    }
}
