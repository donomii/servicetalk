//! Original bounded filesystem primitives; journal policy remains Smalltalk.
use super::*;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const MAX_CONTENTS: usize = 4 * 1024 * 1024;
const MAX_CHILDREN: usize = 100_000;

fn text(path: &Path) -> Result<String, Signal> {
    path.to_str()
        .map(str::to_owned)
        .ok_or_else(|| failure("Non-UTF-8 filenames are unsupported"))
}
fn io_error(error: io::Error) -> Signal {
    failure(format!("File operation: {error}"))
}

impl Runtime {
    pub(super) fn file_primitive(
        &mut self,
        receiver: &Value,
        selector: &str,
        arguments: &[Value],
    ) -> Option<Answer> {
        macro_rules! answer {
            ($count:expr, $body:block) => {
                return Some((|| -> Answer {
                    if arguments.len() != $count {
                        return Err(failure("Wrong argument count"));
                    }
                    $body
                })())
            };
        }
        if selector == "utf8Encoded" && self.string(receiver).is_ok() {
            answer!(0, {
                let bytes = self.string(receiver)?.into_bytes();
                Ok(self.allocate(Object::Bytes(bytes, false)))
            });
        }
        let Value::Reference(id) = receiver else {
            return None;
        };
        match self.heap.objects[*id].clone() {
            Object::FileReference(path) => match selector {
                "/" => answer!(1, {
                    let child = self.string(&arguments[0])?;
                    if Path::new(&child).is_absolute() {
                        return Err(failure("Expected relative child path"));
                    }
                    Ok(self.allocate(Object::FileReference(path.join(child))))
                }),
                "fullName" | "basename" | "basenameWithoutExtension" | "extension" => answer!(0, {
                    let part = match selector {
                        "fullName" => path.as_path(),
                        "basename" => Path::new(path.file_name().unwrap_or_default()),
                        "basenameWithoutExtension" => {
                            Path::new(path.file_stem().unwrap_or_default())
                        }
                        _ => Path::new(path.extension().unwrap_or_default()),
                    };
                    Ok(self.allocate(Object::String(text(part)?)))
                }),
                "isFile" => answer!(0, {
                    let is_file = self
                        .without_heap(|| match fs::metadata(path) {
                            Ok(metadata) => Ok(metadata.is_file()),
                            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
                            Err(error) => Err(error),
                        })?
                        .map_err(io_error)?;
                    Ok(Value::Boolean(is_file))
                }),
                "children" => answer!(0, {
                    let children = self
                        .without_heap(|| -> io::Result<Vec<PathBuf>> {
                            let mut children = Vec::new();
                            for entry in fs::read_dir(path)? {
                                if children.len() == MAX_CHILDREN {
                                    return Err(io::Error::other("Directory entry limit exceeded"));
                                }
                                children.push(entry?.path());
                            }
                            Ok(children)
                        })?
                        .map_err(io_error)?;
                    let values = children
                        .into_iter()
                        .map(|child| self.allocate(Object::FileReference(child)))
                        .collect();
                    Ok(self.allocate(Object::Array(values, false)))
                }),
                "contents" => answer!(0, {
                    let contents = self
                        .without_heap(|| -> io::Result<String> {
                            let file = File::open(path)?;
                            if !file.metadata()?.is_file() {
                                return Err(io::Error::other("Expected regular file"));
                            }
                            let mut bytes = Vec::new();
                            file.take((MAX_CONTENTS + 1) as u64)
                                .read_to_end(&mut bytes)?;
                            if bytes.len() > MAX_CONTENTS {
                                return Err(io::Error::other("File contents exceed 4 MiB"));
                            }
                            String::from_utf8(bytes)
                                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
                        })?
                        .map_err(io_error)?;
                    Ok(self.allocate(Object::String(contents)))
                }),
                "delete" => answer!(0, {
                    self.without_heap(|| fs::remove_file(path))?
                        .map_err(io_error)?;
                    Ok(receiver.clone())
                }),
                "renameTo:" => answer!(1, {
                    let name = self.string(&arguments[0])?;
                    if name.is_empty()
                        || Path::new(&name).file_name() != Some(name.as_ref())
                        || name == "."
                        || name == ".."
                    {
                        return Err(failure("Expected single destination basename"));
                    }
                    let target = path.with_file_name(name);
                    let destination = target.clone();
                    self.without_heap(|| -> io::Result<()> {
                        // Cooperating writers own the directory lock. Refuse to
                        // replace published data; this is not a hostile-writer sandbox.
                        if fs::symlink_metadata(&target).is_ok() {
                            return Err(io::Error::new(
                                io::ErrorKind::AlreadyExists,
                                "Destination already exists",
                            ));
                        }
                        fs::rename(path, target)
                    })?
                    .map_err(io_error)?;
                    self.heap.objects[*id] = Object::FileReference(destination);
                    Ok(receiver.clone())
                }),
                "binaryWriteStream" => answer!(0, {
                    let file = self
                        .without_heap(|| File::create(path))?
                        .map_err(io_error)?;
                    Ok(self.allocate(Object::FileStream(Arc::new(Mutex::new(Some(file))))))
                }),
                _ => None,
            },
            Object::FileStream(stream) => match selector {
                "nextPutAll:" => answer!(1, {
                    let Value::Reference(bytes_id) = arguments[0] else {
                        return Err(failure("Binary stream requires ByteArray"));
                    };
                    let Object::Bytes(bytes, _) = &self.heap.objects[bytes_id] else {
                        return Err(failure("Binary stream requires ByteArray"));
                    };
                    let bytes = bytes.clone();
                    self.without_heap(|| -> io::Result<()> {
                        stream
                            .lock()
                            .unwrap()
                            .as_mut()
                            .ok_or_else(|| io::Error::other("Stream is closed"))?
                            .write_all(&bytes)
                    })?
                    .map_err(io_error)?;
                    Ok(arguments[0].clone())
                }),
                "flush" | "sync" | "close" => answer!(0, {
                    self.without_heap(|| -> io::Result<()> {
                        let mut stream = stream.lock().unwrap();
                        if selector == "close" {
                            stream.take();
                            return Ok(());
                        }
                        let file = stream
                            .as_mut()
                            .ok_or_else(|| io::Error::other("Stream is closed"))?;
                        if selector == "sync" {
                            file.sync_all()
                        } else {
                            file.flush()
                        }
                    })?
                    .map_err(io_error)?;
                    Ok(receiver.clone())
                }),
                _ => None,
            },
            _ => None,
        }
    }
}
