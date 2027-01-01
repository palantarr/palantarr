# palantarr: @NAME@

Plugins for [palantarr](@HOME@), each in its folder under `plugins/`,
with its docs, its browser specs and its image.

`bash check.sh rust web` runs what CI runs. palantarr's own crates, and the
scripts the checks run, are palantarr's at one commit, named in `Cargo.toml`
and `.github/workflows/ci.yml`. To take a newer one, replace it in both:

```sh
sed -i "s/<old commit>/<new commit>/" Cargo.toml .github/workflows/ci.yml
```

[Plugins in repositories of their own](@HOME@/blob/main/docs/developing/plugins/rust.md#in-a-repository-of-its-own)
says how it's worked on beside palantarr, and how its CI signs in.
