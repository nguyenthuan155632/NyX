package dev.nyx.android.link.fake

import dev.nyx.android.link.ChangedFile
import dev.nyx.android.link.ChangedFile.Kind
import dev.nyx.android.link.FileDiff
import dev.nyx.android.link.GitRefusal
import dev.nyx.android.link.GitStatus
import dev.nyx.android.link.Repo

/** The content of the designs of the Git panel. */
object SampleChanges {
    const val API = "api-server"
    const val WEB = "web"
    const val INFRA = "infra"

    val repos = listOf(
        Repo(API, "api-server", "~/code/api-server", "fix/login-timeout", agent = "claude"),
        Repo(WEB, "web", "~/code/web", "feat/new-checkout", agent = "codex"),
        Repo(INFRA, "infra", "~/code/infra", "main"),
    )

    val message = """
        Refresh the token before it expires

        Count from when it was issued, not from page load.
    """.trimIndent()

    val refusal = GitRefusal(
        "The pre-commit check failed.",
        "error src/auth/timeout.ts\n  31:9 'left' is never used",
    )

    val apiServer = GitStatus(
        listOf(
            ChangedFile("src/auth/timeout.ts", Kind.Modified, staged = true, added = 12, removed = 4),
            ChangedFile("src/auth/session.ts", Kind.Modified, staged = true, added = 4, removed = 3),
            ChangedFile("test/timeout.test.ts", Kind.Modified, staged = false, added = 9, removed = 2),
            ChangedFile("src/auth/clock.ts", Kind.Untracked, staged = false, added = 18, removed = 0),
            ChangedFile("src/auth/legacy.ts", Kind.Deleted, staged = false, added = 0, removed = 41),
        ),
    )

    val web = GitStatus(
        listOf(
            ChangedFile("src/pay/form.tsx", Kind.Modified, staged = false, added = 2, removed = 1),
            ChangedFile("src/pay/total.ts", Kind.Modified, staged = false, added = 1, removed = 1),
            ChangedFile("public/card.png", Kind.Added, staged = false, added = 0, removed = 0),
        ),
    )

    val timeout = FileDiff(
        "src/auth/timeout.ts",
        hunksOf(
            """
            @@ -28,4 +28,6 @@ startRefresh
             export function startRefresh(token) {
            -  const ttl = 15 * 60_000
            -  setTimeout(refresh, ttl)
            +  // count from when the token was issued
            +  const age = clock.now() - token.issuedAt
            +  const left = token.lifetime - age - SAFETY_MARGIN
            +  setTimeout(refresh, Math.max(left, 0))
             }
            @@ -47,3 +47,3 @@ refresh
             export function refresh() {
            -  return post('/auth/refresh')
            +  return post('/auth/refresh', { retry: 1, reason: 'expiring' })
             }
            @@ -88,2 +88,3 @@ stopRefresh
             export function stopRefresh() {
            +  clearTimeout(timer)
             }
            """,
        ),
    )

    private val session = FileDiff(
        "src/auth/session.ts",
        hunksOf(
            """
            @@ -1,10 +1,11 @@
             import { post } from '../http'
             import type { Token } from './token'
            -import { ttl } from './legacy'
            +import { clock } from './clock'
             import { log } from '../log'
             
             /** The person who is signed in. */
             export interface Session {
            -  startedAt: number
            +  issuedAt: number
            +  lifetime: number
            -  name: string
            +  name: string | null
             }
            """,
        ),
    )

    private val test = FileDiff(
        "test/timeout.test.ts",
        hunksOf(
            """
            @@ -12,5 +12,12 @@ describe('startRefresh')
             describe('startRefresh', () => {
            -  it('waits a quarter of an hour', () => {
            -    expect(delay()).toBe(900_000)
            +  it('counts from when the token was issued', () => {
            +    clock.set(60_000)
            +    startRefresh({ issuedAt: 0, lifetime: 900_000 })
            +    expect(delay()).toBe(810_000)
            +  })
            +  it('refreshes at once when the token is old', () => {
            +    clock.set(2_000_000)
            +    startRefresh({ issuedAt: 0, lifetime: 900_000 })
            +    expect(delay()).toBe(0)
               })
             })
            """,
        ),
    )

    private val clock = FileDiff("src/auth/clock.ts", hunksOf("@@ -0,0 +1,18 @@\n" + clockText.lines().joinToString("\n") { "+$it" }))

    private val legacy = FileDiff(
        "src/auth/legacy.ts",
        hunksOf("@@ -1,41 +0,0 @@\n" + (1..41).joinToString("\n") { "-export const old$it = ${it * 100}" }),
    )

    private val form = FileDiff(
        "src/pay/form.tsx",
        hunksOf(
            """
            @@ -60,3 +60,4 @@ submit
             function submit(form) {
            -  post('/orders', form.data())
            +  if (!valid(form.card)) return showError(form)
            +  post('/orders', form.data())
             }
            """,
        ),
    )

    private val total = FileDiff(
        "src/pay/total.ts",
        hunksOf(
            """
            @@ -16,4 +16,4 @@ total
             /** What the person pays, in cents. */
             export function total(cart) {
            -  return cart.items.reduce((sum, item) => sum + item.price, 0)
            +  return cart.items.reduce((sum, item) => sum + item.price * item.count, 0)
             }
            """,
        ),
    )

    private val card = FileDiff("public/card.png", emptyList(), binary = true)

    fun diff(path: String): FileDiff? =
        listOf(timeout, session, test, clock, legacy, form, total, card).find { it.path == path }
}

private val clockText = """
    let offset = 0

    /** The time of the server, as far as it is known. */
    export function now(): number {
      return Date.now() + offset
    }

    /** Takes the time from the header of an answer. */
    export function sync(header: string | null) {
      if (header === null) return
      const time = Date.parse(header)
      if (Number.isNaN(time)) return
      offset = time - Date.now()
    }

    export function reset() {
      offset = 0
    }
""".trimIndent()
