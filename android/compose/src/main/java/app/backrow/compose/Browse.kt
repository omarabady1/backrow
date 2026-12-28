package app.backrow.compose

import org.json.JSONObject

/** A title as a list shows it. */
data class Card(
    val kind: String,
    val id: String,
    val name: String,
    val year: String?,
    val poster: String?,
) {
    /** Its own among all titles: a movie and a show can have the same id. */
    val key get() = "$kind/$id"
}

private fun JSONObject.card() = Card(
    kind = getString("kind"),
    id = getString("id"),
    name = getString("name"),
    year = text("year"),
    poster = text("poster"),
)

/** Home, or the list of movies, shows or anime. */
data class Home(
    val category: String = "Home",
    val loading: Boolean = true,
    /** The addons that couldn't be reached. */
    val failed: List<String> = emptyList(),
    /** What to say when there's nothing to browse. */
    val nothing: String? = null,
    val watching: List<Started> = emptyList(),
    val featured: Featured? = null,
    val rows: List<Row> = emptyList(),
    /** An earlier party's movie, to be sure about the rights to before it's started again. */
    val startAgain: String? = null,
)

data class Featured(val card: Card, val background: String?, val description: String?)

/** Its titles come by themselves: see [Browse.titles]. */
data class Row(val key: String, val title: String, val addon: String?)

/** Something to carry on with. */
data class Started(
    val key: String,
    val name: String,
    val line: String,
    val picture: String?,
    /** For when there's no such picture, whatever the addon says. */
    val wide: String?,
    val part: Float?,
)

/** What was put aside for later. */
data class MyList(val titles: List<Card> = emptyList(), val nothing: String? = null)

data class Titles(val titles: List<Card>, val failed: Boolean, val empty: Boolean)

data class Search(
    val query: String,
    /** Nothing while the addons are being asked. */
    val groups: List<Group>?,
    val failed: List<String>,
)

data class Group(val name: String, val titles: List<Card>)

/** A title's page. */
data class Title(
    val kind: String,
    val id: String,
    val name: String,
    val poster: String?,
    val background: String?,
    val description: String?,
    val facts: String,
    val rating: String?,
    val directors: List<String>,
    val cast: List<String>,
    /** The details are here. */
    val ready: Boolean,
    val problem: String?,
    /** It's on My List. */
    val listed: Boolean,
    /** "Play S1 E2" */
    val play: String,
    /** "Download S1 E2" */
    val download: String,
    /** The id of the movie or the episode that these are for. */
    val next: String,
    val episodes: Episodes?,
    val from: String?,
) {
    /** What its download, or that of one of its episodes, is known by. */
    fun key(id: String) = "$kind/$id"
}

data class Episodes(val seasons: List<Season>, val season: Int, val episodes: List<Episode>)

data class Season(val number: Int, val name: String)

data class Episode(
    val id: String,
    val number: Int,
    val name: String,
    val released: String?,
    /** It isn't out yet. */
    val toCome: Boolean,
    val overview: String?,
    val picture: String?,
)

/** A show's episodes over the player. */
data class Panel(
    val show: String,
    /** The one that's playing, when it's known. */
    val current: String?,
    val list: Episodes?,
    val problem: String?,
)

private fun JSONObject.episodes() = Episodes(
    seasons = list("seasons") { Season(it.getInt("number"), it.getString("name")) },
    season = getInt("season"),
    episodes = list("episodes", Episode::id) {
        Episode(
            id = it.getString("id"),
            number = it.getInt("number"),
            name = it.getString("name"),
            released = it.text("released"),
            toCome = it.getBoolean("to_come"),
            overview = it.text("overview"),
            picture = it.text("picture"),
        )
    },
)

/** Finding something to watch, as `view/browse.rs` has it. */
object Browse {
    val home = Area("home") { json ->
        if (json == null) return@Area Home()
        Home(
            category = json.getString("category"),
            loading = json.getBoolean("loading"),
            failed = json.words("failed"),
            nothing = json.text("nothing"),
            watching = json.list("watching", Started::key) {
                Started(
                    key = it.getString("key"),
                    name = it.getString("name"),
                    line = it.getString("line"),
                    picture = it.text("picture"),
                    wide = it.text("wide"),
                    part = if (it.isNull("part")) null else it.getDouble("part").toFloat(),
                )
            },
            featured = json.optJSONObject("featured")?.let {
                Featured(
                    it.getJSONObject("card").card(),
                    it.text("background"),
                    it.text("description"),
                )
            },
            rows = json.list("rows", Row::key) {
                Row(it.getString("key"), it.getString("title"), it.text("addon"))
            },
            startAgain = json.optJSONObject("question")?.getString("title"),
        )
    }.now

    val myList = Area("my_list") { json ->
        if (json == null) return@Area MyList()
        MyList(json.list("titles", Card::key) { it.card() }, json.text("nothing"))
    }.now

    /** Nothing while nothing is typed. */
    val search = Area("search") { json ->
        json?.let {
            Search(
                query = it.getString("query"),
                groups = it.optJSONArray("groups")?.map { group ->
                    Group(group.getString("name"), group.list("titles") { card -> card.card() })
                },
                failed = it.words("failed"),
            )
        }
    }.now

    /** Nothing unless one is open. */
    val title = Area("title") { json ->
        json?.let {
            Title(
                kind = it.getString("kind"),
                id = it.getString("id"),
                name = it.getString("name"),
                poster = it.text("poster"),
                background = it.text("background"),
                description = it.text("description"),
                facts = it.getString("facts"),
                rating = it.text("rating"),
                directors = it.words("directors"),
                cast = it.words("cast"),
                ready = it.getBoolean("ready"),
                problem = it.text("problem"),
                listed = it.getBoolean("listed"),
                play = it.getString("play"),
                download = it.getString("download"),
                next = it.getString("next"),
                episodes = it.optJSONObject("episodes")?.episodes(),
                from = it.text("from"),
            )
        }
    }.now

    /** Nothing unless it's open. */
    val panel = Area("episodes") { json ->
        json?.let {
            Panel(
                show = it.getString("show"),
                current = it.text("current"),
                list = it.optJSONObject("list")?.episodes(),
                problem = it.text("problem"),
            )
        }
    }.now

    private val rows = HashMap<String, Area<Titles?>>()

    /** A row's titles. Nothing until they've been asked for with [more]. */
    fun titles(row: String) = synchronized(rows) {
        rows.getOrPut(row) {
            Area("row:$row") { json ->
                json?.let {
                    Titles(
                        it.list("titles") { card -> card.card() },
                        it.getBoolean("failed"),
                        it.getBoolean("empty"),
                    )
                }
            }
        }
    }.now

    private fun send(what: String, vararg with: Pair<String, Any?>) =
        Areas.send("browse", what, *with)

    fun show(category: String) = send("show", "category" to category)

    /** Asks once more for whatever couldn't be reached. */
    fun again() = send("again")

    /** A row came on screen, or is to be tried again. */
    fun more(row: String) = send("more", "row" to row)

    /** The row shows its titles up to this one. */
    fun rowShows(row: String, to: Int) = send("rowShows", "row" to row, "to" to to)
    fun search(words: String) = send("search", "words" to words)
    fun open(card: Card) = send(
        "open",
        "kind" to card.kind,
        "id" to card.id,
        "name" to card.name,
        "poster" to card.poster,
    )

    fun close() = send("close")
    fun season(season: Int) = send("season", "season" to season)

    /** The open title, or one of its episodes. */
    fun play(episode: String? = null) = send("play", "episode" to episode)

    /** The same, to have it on the phone. */
    fun download(episode: String? = null) = send("download", "episode" to episode)

    /** Puts the open title on My List, or takes it off. */
    fun list(on: Boolean) = send("list", "on" to on)
    fun carryOn(key: String) = send("carryOn", "key" to key)
    fun forget(key: String) = send("forget", "key" to key)
    fun answer(yes: Boolean) = send("answer", "yes" to yes)
    fun panelSeason(season: Int) = send("panelSeason", "season" to season)
    fun playEpisode(episode: String) = send("playEpisode", "episode" to episode)
    fun closePanel() = send("closePanel")
}
