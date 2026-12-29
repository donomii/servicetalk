# Pharo source and history

Imported from https://github.com/pharo-project/pharo on 2026-12-28.

- Source snapshot: branch `Pharo15`, commit `62d432c7705c41cf9fa0681a9a0285fc71d1f6c8`.
- Location: `vendor/pharo/`.
- License: MIT with parts under Apache; the original license and notices are retained.
- Default-branch ancestry: **37,605 commits**, beginning 2016-07-25.
- All upstream branches and tags together: **38,664 distinct commits**.
- Source clone: `/home/void/pharo`, a full, non-shallow clone.

The source is imported with `git subtree add` **without `--squash`**. The subtree
merge has the original Pharo tip as a parent. Original commit IDs, authors,
dates, messages, trees, and ancestry are preserved. Historical paths before the
import are at the repository root; use the upstream refs when browsing those
paths, rather than expecting every historical path to start with `vendor/pharo`.

To preserve history that is not on the default branch, the original branch tips
are also retained as snapshot tags `pharo/branches/<branch>` and all original
tags as `pharo/releases/<tag>`. Annotated tags retain their original tag objects.
These tags are part of the ServiceTalk repository, not just local remote refs.
`upstream/pharo-refs.txt` records the original refs and object IDs.
The `pharo-upstream` remote points to the original GitHub repository.

Examples:

```sh
git merge-base --is-ancestor 62d432c7705c41cf9fa0681a9a0285fc71d1f6c8 main
git rev-list --count pharo/branches/Pharo15
git log pharo/branches/Pharo15
git show pharo/branches/Pharo13:src/Zinc-HTTP/ZnClient.class.st
git tag --list 'pharo/*'
```

A normal full clone downloads the imported ancestry and tags. To explicitly
fetch every preserved tag in an existing clone, use `git fetch origin --tags`.

## Executable runtime

The vendored tree is the latest Pharo development source. The PoC runs on a
separately downloaded, prebuilt Pharo 13 image, so it does not require
bootstrapping the full development system. That image is built from upstream
commit `471805b689` (Pharo 13 build 757), which is also retained in the imported
history under the Pharo13 branch. The VM is version 10.3.13, commit `b3d41c1`.
The Pharo VM is a separate upstream project: https://github.com/pharo-project/pharo-vm.
Its source history is not part of the Pharo image repository imported here.

`scripts/setup` downloads versioned upstream artifacts and verifies their
SHA-256 digests. `runtime.lock.json` records the URLs and hashes. Downloaded
binaries/images and local logs are ignored by Git.

## Persistence API references

Inventory/order serialization, file writes, synchronization, rename, and replay
run in Pharo using the already licensed/vendored APIs. Public source references:
[File](https://github.com/pharo-project/pharo/blob/62d432c7705c41cf9fa0681a9a0285fc71d1f6c8/src/Files/File.class.st),
[AbstractBinaryFileStream](https://github.com/pharo-project/pharo/blob/62d432c7705c41cf9fa0681a9a0285fc71d1f6c8/src/Files/AbstractBinaryFileStream.class.st),
and [FileReference](https://github.com/pharo-project/pharo/blob/62d432c7705c41cf9fa0681a9a0285fc71d1f6c8/src/FileSystem-Core/FileReference.class.st).
The implementation is tested with the pinned Pharo 13 runtime above.

The existing Python launcher dependency supplies only OS locking via the standard
library's [fcntl.flock](https://docs.python.org/3/library/fcntl.html#fcntl.flock).
Python is open source under the [PSF License and incorporated notices](https://docs.python.org/3/license.html).
No additional third-party package or copied implementation is introduced; Python
is supplied by the host rather than redistributed in this repository.

## Admission and concurrency API references

The mailbox admission lock uses Pharo's existing
[Semaphore](https://github.com/pharo-project/pharo/blob/62d432c7705c41cf9fa0681a9a0285fc71d1f6c8/src/Kernel/Semaphore.class.st)
mutual exclusion API. The HTTP connection limit uses
[ZnServer](https://github.com/pharo-project/pharo/blob/62d432c7705c41cf9fa0681a9a0285fc71d1f6c8/src/Zinc-HTTP/ZnServer.class.st)
and its
[managed connection implementation](https://github.com/pharo-project/pharo/blob/62d432c7705c41cf9fa0681a9a0285fc71d1f6c8/src/Zinc-HTTP/ZnManagingMultiThreadedServer.class.st).
These sources are already vendored with their original license notices; no
additional implementation is copied. Behavior is tested with the pinned Pharo 13
runtime, including mailbox saturation and receiver failure.

## Dynamic binding API reference

The original Rust runtime supports the class-side `DynamicVariable value` and
`value:during:` API used by shared request context. Public reference declarations:
[DynamicVariable](https://github.com/pharo-project/pharo/blob/62d432c7705c41cf9fa0681a9a0285fc71d1f6c8/src/Kernel/DynamicVariable.class.st)
and [ProcessSpecificVariable](https://github.com/pharo-project/pharo/blob/62d432c7705c41cf9fa0681a9a0285fc71d1f6c8/src/Kernel/ProcessSpecificVariable.class.st),
under the preserved Pharo MIT notices. Only the API/behavior is referenced; no
implementation is copied. Rust uses an original per-interpreter-process class-keyed
map, and comparison tests use Pharo's independent implementation. The supported
subset has nil defaults, nested bindings and no inheritance on fork; general
process-specific-variable instances, default hooks and inheritable overrides
are outside this runtime's current API.
