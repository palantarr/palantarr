// Imported by a test that makes repositories of its own: git reads GIT_DIR
// and the like before the folder it's run in, so with those set (a hook's
// environment, a shell working on another tree) the test's commits, branches
// and tags would land in that repository instead.
for (const name of Object.keys(process.env)) {
  if (/^GIT_(DIR|WORK_TREE|INDEX_FILE|COMMON_DIR|OBJECT_DIRECTORY|ALTERNATE_OBJECT_DIRECTORIES|NAMESPACE|PREFIX|CONFIG.*)$/i.test(name)) {
    delete process.env[name];
  }
}
