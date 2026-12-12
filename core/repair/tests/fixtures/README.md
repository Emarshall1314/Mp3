# Repair fixtures

`synthetic-*` files are hand-written in the documented format of the service they stand for
(MusicBrainz web service v2, JSON), because this development environment can't reach
musicbrainz.org. `recorded-*` files, once they exist, are real answers captured with
`cargo run -p xtask -- record-fixtures` and replace the synthetic ones.

The releases, ids and labels below are invented.
