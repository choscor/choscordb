#include "bridge/saved_sql.h"
#include "bridge/rust_text.h"

namespace choscordb {
using bridge_detail::fromRust;
using bridge_detail::utf8View;

SavedSqlListing loadSavedSql(const QString& root, const QString& sort) {
    SavedSqlListing result;
    if (!root.isValidUtf16()) {
        result.error = bridge_detail::invalidPathText();
        return result;
    }
    const auto encoded = root.toUtf8();
    const auto sortBytes = sort.toUtf8();
    const auto dto = saved_sql_list_directory(utf8View(encoded), utf8View(sortBytes));
    result.error = fromRust(dto.error);
    result.hasMore = dto.has_more;
    result.limit = dto.limit;
    result.errors = bridge_detail::fromRustStrings(dto.errors);
    for (const auto& entry : dto.entries)
        result.entries.append({fromRust(entry.path), fromRust(entry.relative_path), entry.folder,
                               fromRust(entry.keyword)});
    for (const auto& snippet : dto.snippets)
        result.snippets.append(
            {fromRust(snippet.label), fromRust(snippet.insert_text), fromRust(snippet.kind)});
    return result;
}

SavedSqlIdentity savedSqlIdentity(const QString& path) {
    if (!path.isValidUtf16())
        return {{}, bridge_detail::invalidPathText()};
    const auto encoded = path.toUtf8();
    const auto dto = saved_sql_document_identity(utf8View(encoded));
    return {fromRust(dto.path), fromRust(dto.error)};
}

QString savedSqlRoot(const QString& storagePath, const QString& defaultDataDirectory) {
    const auto storage = storagePath.toUtf8();
    const auto fallback = defaultDataDirectory.toUtf8();
    return fromRust(saved_sql_root(utf8View(storage), utf8View(fallback)));
}

QString prepareSavedSqlDirectory(const QString& root) {
    if (!root.isValidUtf16())
        return bridge_detail::invalidPathText();
    const auto encoded = root.toUtf8();
    return fromRust(saved_sql_prepare_directory(utf8View(encoded)));
}
}
