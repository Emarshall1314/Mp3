# Repair fixtures

`synthetic-*` files are hand-written in the documented format of the service they stand for
(MusicBrainz web service v2, JSON), because this development environment can't reach
musicbrainz.org. `recorded-*` files, once they exist, are real answers captured with
`cargo xtask record-fixtures` (see `docs/VOICE_AND_REPAIR.md`, "Recorded responses"):
`recorded-ai-<provider>-<feature>.json` (a provider's answers to the capability probes) and
`recorded-mb-release-<id>.json` (MusicBrainz release lookups). `core/api/tests/recorded.rs`
replays them.

The releases, ids and labels below are invented.

`synthetic-<provider>-release-*.json` are AI answers to the `release_choice` tool, hand-written
in each provider's documented response format (Anthropic, Gemini, OpenAI). They check that an
answer from any format is read the same way, including an abstention and an index outside the
candidate list.

`synthetic-acoustid-*.json` are AcoustID v2 lookup answers in the documented format
(`meta=recordings+releaseids`), including an error answer.

Recorded so far (2026-12-12, MusicBrainz web service v2): Kind of Blue (Miles Davis), OK Computer
(Radiohead), and The Four Seasons (Vivaldi; work and composer relationships); Mutter (Rammstein)
and Spider-Man: Original Motion Picture Score (Danny Elfman), looked up with `genres` for the
genre checks. Real facts about
public releases; no audio.
