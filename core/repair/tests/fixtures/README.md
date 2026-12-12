# Repair fixtures

`synthetic-*` files are hand-written in the documented format of the service they stand for
(MusicBrainz web service v2, JSON), because this development environment can't reach
musicbrainz.org. `recorded-*` files, once they exist, are real answers captured with
`cargo run -p xtask -- record-fixtures` and replace the synthetic ones.

The releases, ids and labels below are invented.

`synthetic-<provider>-release-*.json` are AI answers to the `release_choice` tool, hand-written
in each provider's documented response format (Anthropic, Gemini, OpenAI). They check that an
answer from any format is read the same way, including an abstention and an index outside the
candidate list.

`synthetic-acoustid-*.json` are AcoustID v2 lookup answers in the documented format
(`meta=recordings+releaseids`), including an error answer.
