#include "design_system/icons.h"

#include <QDebug>
#include <QHash>
#include <QIconEngine>
#include <QMutex>
#include <QPainter>
#include <QPixmap>
#include <QResource>
#include <QSvgRenderer>

#include <memory>
#include <utility>

int qInitResources_resources();

namespace choscordb::design {
namespace {

QByteArray themedSvg(Icon icon, const QColor& color) {
    QResource source(iconResourcePath(icon));
    if (!source.isValid()) {
        return {};
    }
    auto svg = source.uncompressedData();
    if (icon == Icon::AppMark || icon == Icon::PostgreSQL || icon == Icon::SQLite ||
        icon == Icon::MySQL || icon == Icon::MariaDB || icon == Icon::Oracle ||
        icon == Icon::SqlServer || icon == Icon::DuckDb) {
        return svg;
    }
    return svg.replace("currentColor", color.name(QColor::HexRgb).toUtf8());
}

QPixmap renderSvg(const QByteArray& svg, const QSize& logicalSize, qreal scale) {
    if (logicalSize.isEmpty() || scale <= 0) {
        return {};
    }
    QSvgRenderer renderer(svg);
    if (!renderer.isValid()) {
        return {};
    }
    QPixmap result((QSizeF(logicalSize) * scale).toSize());
    result.fill(Qt::transparent);
    result.setDevicePixelRatio(scale);
    QPainter painter(&result);
    renderer.render(&painter, QRectF(QPointF{}, QSizeF(logicalSize)));
    return result;
}

struct PixmapKey {
    QSize size;
    qreal scale = 1;
    bool operator==(const PixmapKey&) const = default;
};
size_t qHash(const PixmapKey& key, size_t seed = 0) {
    return qHashMulti(seed, key.size.width(), key.size.height(), key.scale);
}

class SvgIconEngine final : public QIconEngine {
  public:
    explicit SvgIconEngine(QByteArray svg) : svg_(std::move(svg)) {}

    void paint(QPainter* painter, const QRect& rect, QIcon::Mode, QIcon::State) override {
        if (!renderer_) // perf-ok: parsed once per engine, then reused.
            renderer_ = std::make_unique<QSvgRenderer>(svg_);
        renderer_->render(painter, QRectF(rect));
    }

    QPixmap pixmap(const QSize& size, QIcon::Mode mode, QIcon::State state) override {
        return scaledPixmap(size, mode, state, 1.0);
    }

    QPixmap scaledPixmap(const QSize& size, QIcon::Mode, QIcon::State, qreal scale) override {
        const PixmapKey key{size, scale};
        if (const auto found = pixmaps_.constFind(key); found != pixmaps_.cend())
            return found.value();
        auto rendered = renderSvg(svg_, size, scale);
        if (pixmaps_.size() >= 16)
            pixmaps_.clear();
        pixmaps_.insert(key, rendered);
        return rendered;
    }

    [[nodiscard]] QIconEngine* clone() const override { return new SvgIconEngine(svg_); }
    [[nodiscard]] bool isNull() override { return svg_.isEmpty(); }
    [[nodiscard]] QString key() const override { return QStringLiteral("ChoscorDBSvgIcon"); }

  private:
    QByteArray svg_;
    std::unique_ptr<QSvgRenderer> renderer_;
    QHash<PixmapKey, QPixmap> pixmaps_;
};

}

QList<IconDefinition> iconCatalog() {
    ::qInitResources_resources();
    return {
        {Icon::Code, QStringLiteral("code"), QStringLiteral("desktop/resources/icons/code.svg")},
        {Icon::Table, QStringLiteral("table"), QStringLiteral("desktop/resources/icons/table.svg")},
        {Icon::GridFour, QStringLiteral("grid-four"),
         QStringLiteral("desktop/resources/icons/grid-four.svg")},
        {Icon::Folder, QStringLiteral("folder"),
         QStringLiteral("desktop/resources/icons/folder.svg")},
        {Icon::File, QStringLiteral("file"), QStringLiteral("desktop/resources/icons/file.svg")},
        {Icon::Key, QStringLiteral("key"), QStringLiteral("desktop/resources/icons/key.svg")},
        {Icon::Link, QStringLiteral("link"), QStringLiteral("desktop/resources/icons/link.svg")},
        {Icon::Eye, QStringLiteral("eye"), QStringLiteral("desktop/resources/icons/eye.svg")},
        {Icon::EyeSlash, QStringLiteral("eye-slash"),
         QStringLiteral("desktop/resources/icons/eye-slash.svg")},
        {Icon::Trash, QStringLiteral("trash"), QStringLiteral("desktop/resources/icons/trash.svg")},
        {Icon::ArrowUp, QStringLiteral("arrow-up"),
         QStringLiteral("desktop/resources/icons/arrow-up.svg")},
        {Icon::ArrowDown, QStringLiteral("arrow-down"),
         QStringLiteral("desktop/resources/icons/arrow-down.svg")},
        {Icon::Undo, QStringLiteral("arrow-u-up-left"),
         QStringLiteral("desktop/resources/icons/arrow-u-up-left.svg")},
        {Icon::Redo, QStringLiteral("arrow-u-up-right"),
         QStringLiteral("desktop/resources/icons/arrow-u-up-right.svg")},
        {Icon::AppMark, QStringLiteral("app-mark"),
         QStringLiteral("desktop/resources/icons/app-mark.svg")},
        {Icon::Run, QStringLiteral("play"), QStringLiteral("desktop/resources/icons/play.svg")},
        {Icon::Cancel, QStringLiteral("stop"), QStringLiteral("desktop/resources/icons/stop.svg")},
        {Icon::Add, QStringLiteral("plus"), QStringLiteral("desktop/resources/icons/plus.svg")},
        {Icon::Refresh, QStringLiteral("arrow-clockwise"),
         QStringLiteral("desktop/resources/icons/arrow-clockwise.svg")},
        {Icon::Close, QStringLiteral("x"), QStringLiteral("desktop/resources/icons/x.svg")},
        {Icon::Square, QStringLiteral("square"),
         QStringLiteral("desktop/resources/icons/square.svg")},
        {Icon::Prohibit, QStringLiteral("prohibit"),
         QStringLiteral("desktop/resources/icons/prohibit.svg")},
        {Icon::CaretDown, QStringLiteral("caret-down"),
         QStringLiteral("desktop/resources/icons/caret-down.svg")},
        {Icon::CaretRight, QStringLiteral("caret-right"),
         QStringLiteral("desktop/resources/icons/caret-right.svg")},
        {Icon::CaretLeft, QStringLiteral("caret-left"),
         QStringLiteral("desktop/resources/icons/caret-left.svg")},
        {Icon::CaretUpDown, QStringLiteral("caret-up-down"),
         QStringLiteral("desktop/resources/icons/caret-up-down.svg")},
        {Icon::Search, QStringLiteral("magnifying-glass"),
         QStringLiteral("desktop/resources/icons/magnifying-glass.svg")},
        {Icon::PostgreSQL, QStringLiteral("postgresql"),
         QStringLiteral("desktop/resources/icons/postgresql.svg")},
        {Icon::MySQL, QStringLiteral("mysql"), QStringLiteral("desktop/resources/icons/mysql.svg")},
        {Icon::MariaDB, QStringLiteral("mariadb"),
         QStringLiteral("desktop/resources/icons/mariadb.svg")},
        {Icon::Oracle, QStringLiteral("oracle"),
         QStringLiteral("desktop/resources/icons/oracle.svg")},
        {Icon::SqlServer, QStringLiteral("sqlserver"),
         QStringLiteral("desktop/resources/icons/sqlserver.svg")},
        {Icon::DuckDb, QStringLiteral("duckdb"),
         QStringLiteral("desktop/resources/icons/duckdb.svg")},
        {Icon::SQLite, QStringLiteral("sqlite"),
         QStringLiteral("desktop/resources/icons/sqlite.svg")},
        {Icon::Database, QStringLiteral("database"),
         QStringLiteral("desktop/resources/icons/database.svg")},
        {Icon::Check, QStringLiteral("check"), QStringLiteral("desktop/resources/icons/check.svg")},
        {Icon::CheckCircle, QStringLiteral("check-circle"),
         QStringLiteral("desktop/resources/icons/check-circle.svg")},
        {Icon::Settings, QStringLiteral("sliders-horizontal"),
         QStringLiteral("desktop/resources/icons/sliders-horizontal.svg")},
        {Icon::Warning, QStringLiteral("warning"),
         QStringLiteral("desktop/resources/icons/warning.svg")},
        {Icon::Error, QStringLiteral("warning-octagon"),
         QStringLiteral("desktop/resources/icons/warning-octagon.svg")},
        {Icon::Loader, QStringLiteral("circle-notch"),
         QStringLiteral("desktop/resources/icons/circle-notch.svg")},
        {Icon::Copy, QStringLiteral("copy"), QStringLiteral("desktop/resources/icons/copy.svg")},
        {Icon::Export, QStringLiteral("download-simple"),
         QStringLiteral("desktop/resources/icons/download-simple.svg")},
    };
}

QString iconResourcePath(Icon icon) {
    switch (icon) {
    case Icon::Code:
        return QStringLiteral(":/icons/code.svg");
    case Icon::Table:
        return QStringLiteral(":/icons/table.svg");
    case Icon::GridFour:
        return QStringLiteral(":/icons/grid-four.svg");
    case Icon::Folder:
        return QStringLiteral(":/icons/folder.svg");
    case Icon::File:
        return QStringLiteral(":/icons/file.svg");
    case Icon::Key:
        return QStringLiteral(":/icons/key.svg");
    case Icon::Link:
        return QStringLiteral(":/icons/link.svg");
    case Icon::Eye:
        return QStringLiteral(":/icons/eye.svg");
    case Icon::EyeSlash:
        return QStringLiteral(":/icons/eye-slash.svg");
    case Icon::Trash:
        return QStringLiteral(":/icons/trash.svg");
    case Icon::ArrowUp:
        return QStringLiteral(":/icons/arrow-up.svg");
    case Icon::ArrowDown:
        return QStringLiteral(":/icons/arrow-down.svg");
    case Icon::Undo:
        return QStringLiteral(":/icons/arrow-u-up-left.svg");
    case Icon::Redo:
        return QStringLiteral(":/icons/arrow-u-up-right.svg");
    case Icon::AppMark:
        return QStringLiteral(":/icons/app-mark.svg");
    case Icon::Run:
        return QStringLiteral(":/icons/play.svg");
    case Icon::Cancel:
        return QStringLiteral(":/icons/stop.svg");
    case Icon::Add:
        return QStringLiteral(":/icons/plus.svg");
    case Icon::Refresh:
        return QStringLiteral(":/icons/arrow-clockwise.svg");
    case Icon::Close:
        return QStringLiteral(":/icons/x.svg");
    case Icon::Square:
        return QStringLiteral(":/icons/square.svg");
    case Icon::Prohibit:
        return QStringLiteral(":/icons/prohibit.svg");
    case Icon::CaretDown:
        return QStringLiteral(":/icons/caret-down.svg");
    case Icon::CaretRight:
        return QStringLiteral(":/icons/caret-right.svg");
    case Icon::CaretUpDown:
        return QStringLiteral(":/icons/caret-up-down.svg");
    case Icon::CaretLeft:
        return QStringLiteral(":/icons/caret-left.svg");
    case Icon::Search:
        return QStringLiteral(":/icons/magnifying-glass.svg");
    case Icon::PostgreSQL:
        return QStringLiteral(":/icons/postgresql.svg");
    case Icon::MySQL:
        return QStringLiteral(":/icons/mysql.svg");
    case Icon::MariaDB:
        return QStringLiteral(":/icons/mariadb.svg");
    case Icon::Oracle:
        return QStringLiteral(":/icons/oracle.svg");
    case Icon::SqlServer:
        return QStringLiteral(":/icons/sqlserver.svg");
    case Icon::DuckDb:
        return QStringLiteral(":/icons/duckdb.svg");
    case Icon::SQLite:
        return QStringLiteral(":/icons/sqlite.svg");
    case Icon::Database:
        return QStringLiteral(":/icons/database.svg");
    case Icon::Check:
        return QStringLiteral(":/icons/check.svg");
    case Icon::CheckCircle:
        return QStringLiteral(":/icons/check-circle.svg");
    case Icon::Settings:
        return QStringLiteral(":/icons/sliders-horizontal.svg");
    case Icon::Warning:
        return QStringLiteral(":/icons/warning.svg");
    case Icon::Error:
        return QStringLiteral(":/icons/warning-octagon.svg");
    case Icon::Loader:
        return QStringLiteral(":/icons/circle-notch.svg");
    case Icon::Copy:
        return QStringLiteral(":/icons/copy.svg");
    case Icon::Export:
        return QStringLiteral(":/icons/download-simple.svg");
    }
    return {};
}

namespace {
struct IconKey {
    Icon icon;
    QRgb color;
    int size;
    bool operator==(const IconKey&) const = default;
};
size_t qHash(const IconKey& key, size_t seed = 0) {
    return qHashMulti(seed, static_cast<int>(key.icon), key.color, key.size);
}
QIcon createThemedIcon(Icon icon, const QColor& color, int size) {
    auto svg = themedSvg(icon, color);
    if (!renderSvg(svg, QSize(size, size), 1.0).isNull()) {
        return QIcon(new SvgIconEngine(std::move(svg)));
    }
    qWarning() << "Could not render required SVG icon:" << iconResourcePath(icon);
    return {};
}
}

QIcon themedIcon(Icon icon, const QColor& color, int size) {
    ::qInitResources_resources();
    static QMutex mutex;
    static QHash<IconKey, QIcon> cache;
    const IconKey key{icon, color.rgba(), size};
    const QMutexLocker locker(&mutex);
    if (const auto found = cache.constFind(key); found != cache.cend())
        return found.value();
    auto created = createThemedIcon(icon, color, size);
    if (cache.size() >= 512)
        cache.clear();
    cache.insert(key, created);
    return created;
}

Icon driverIcon(const QString& driver) {
    if (driver == QLatin1String("sqlite"))
        return Icon::SQLite;
    if (driver == QLatin1String("postgres"))
        return Icon::PostgreSQL;
    if (driver == QLatin1String("mysql"))
        return Icon::MySQL;
    if (driver == QLatin1String("mariadb"))
        return Icon::MariaDB;
    if (driver == QLatin1String("oracle"))
        return Icon::Oracle;
    if (driver == QLatin1String("sqlserver"))
        return Icon::SqlServer;
    if (driver == QLatin1String("duckdb"))
        return Icon::DuckDb;
    return Icon::Database;
}
}
