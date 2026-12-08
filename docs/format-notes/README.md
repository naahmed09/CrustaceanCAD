# Format notes

One file per black-box experiment or spec clarification. Each note records:

1. **Question**: what we did not know.
2. **Fixture**: the file used, its SHA-256 and the corpus manifest entry.
3. **Producer**: the application and version that wrote the file.
4. **Observation**: what we saw, with exact values where possible.
5. **Conclusion**: what the implementation does because of it.

Only public sources and our own experiments go here. Never record anything taken from decompiled proprietary binaries or GPL source.
