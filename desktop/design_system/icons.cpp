#include "design_system/icons.h"

#include <QDebug>
#include <QHash>
#include <QIconEngine>
#include <QMutex>
#include <QPainter>
#include <QPixmap>
#include <QResource>
#include <QSvgRenderer>

#include <algorithm>
#include <iterator>
#include <memory>
#include <utility>

int qInitResources_resources();

namespace choscordb::design {
namespace {
struct DriverIcon {
    QLatin1String driver;
    Icon icon;
};
constexpr DriverIcon driverIcons[] = {
    {QLatin1String("sqlite"), Icon::SQLite},
    {QLatin1String("postgres"), Icon::PostgreSQL},
    {QLatin1String("mysql"), Icon::MySQL},
    {QLatin1String("mariadb"), Icon::MariaDB},
    {QLatin1String("oracle"), Icon::Oracle},
    {QLatin1String("sqlserver"), Icon::SqlServer},
    {QLatin1String("duckdb"), Icon::DuckDb},
    {QLatin1String("clickhouse"), Icon::ClickHouse},
    {QLatin1String("mongodb"), Icon::MongoDb},
    {QLatin1String("redis"), Icon::Redis},
    {QLatin1String("valkey"), Icon::Valkey},
    {QLatin1String("cassandra"), Icon::Cassandra},
    {QLatin1String("scylladb"), Icon::ScyllaDb},
    {QLatin1String("influxdb"), Icon::InfluxDb},
    {QLatin1String("elasticsearch"), Icon::Elasticsearch},
    {QLatin1String("dynamodb"), Icon::DynamoDb},
};

struct DimMark {
    Icon icon;
    const char* ink;
    const char* inkOnDark;
};
constexpr DimMark dimMarks[] = {
    {Icon::MySQL, "#00618A", "#86CBEA"},
    {Icon::MariaDB, "#1f305f", "#aebdec"},
};
QByteArray themedSvg(Icon icon, const QColor& color) {
    QResource source(iconResourcePath(icon));
    if (!source.isValid()) {
        return {};
    }
    auto svg = source.uncompressedData();
    if (icon == Icon::AppMark || std::ranges::contains(driverIcons, icon, &DriverIcon::icon)) {
        const auto* dim = std::ranges::find(dimMarks, icon, &DimMark::icon);
        return dim != std::end(dimMarks) && color.lightnessF() > 0.5
                   ? svg.replace(dim->ink, dim->inkOnDark)
                   : svg;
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

namespace {
struct IconName {
    Icon icon;
    QLatin1String name;
};
constexpr IconName iconNames[] = {
    {Icon::Code, QLatin1String("code")},
    {Icon::Table, QLatin1String("table")},
    {Icon::GridFour, QLatin1String("grid-four")},
    {Icon::Folder, QLatin1String("folder")},
    {Icon::File, QLatin1String("file")},
    {Icon::Key, QLatin1String("key")},
    {Icon::Link, QLatin1String("link")},
    {Icon::Eye, QLatin1String("eye")},
    {Icon::EyeSlash, QLatin1String("eye-slash")},
    {Icon::Trash, QLatin1String("trash")},
    {Icon::ArrowUp, QLatin1String("arrow-up")},
    {Icon::ArrowDown, QLatin1String("arrow-down")},
    {Icon::Undo, QLatin1String("arrow-u-up-left")},
    {Icon::Redo, QLatin1String("arrow-u-up-right")},
    {Icon::SidePanel, QLatin1String("square-split-horizontal")},
    {Icon::AppMark, QLatin1String("app-mark")},
    {Icon::Run, QLatin1String("play")},
    {Icon::Cancel, QLatin1String("stop")},
    {Icon::Add, QLatin1String("plus")},
    {Icon::Refresh, QLatin1String("arrow-clockwise")},
    {Icon::Close, QLatin1String("x")},
    {Icon::Square, QLatin1String("square")},
    {Icon::Prohibit, QLatin1String("prohibit")},
    {Icon::CaretDown, QLatin1String("caret-down")},
    {Icon::CaretRight, QLatin1String("caret-right")},
    {Icon::CaretLeft, QLatin1String("caret-left")},
    {Icon::CaretUpDown, QLatin1String("caret-up-down")},
    {Icon::Search, QLatin1String("magnifying-glass")},
    {Icon::PostgreSQL, QLatin1String("postgresql")},
    {Icon::MySQL, QLatin1String("mysql")},
    {Icon::MariaDB, QLatin1String("mariadb")},
    {Icon::Oracle, QLatin1String("oracle")},
    {Icon::SqlServer, QLatin1String("sqlserver")},
    {Icon::DuckDb, QLatin1String("duckdb")},
    {Icon::ClickHouse, QLatin1String("clickhouse")},
    {Icon::MongoDb, QLatin1String("mongodb")},
    {Icon::Redis, QLatin1String("redis")},
    {Icon::Valkey, QLatin1String("valkey")},
    {Icon::Cassandra, QLatin1String("cassandra")},
    {Icon::ScyllaDb, QLatin1String("scylladb")},
    {Icon::InfluxDb, QLatin1String("influxdb")},
    {Icon::Elasticsearch, QLatin1String("elasticsearch")},
    {Icon::DynamoDb, QLatin1String("dynamodb")},
    {Icon::SQLite, QLatin1String("sqlite")},
    {Icon::Database, QLatin1String("database")},
    {Icon::Check, QLatin1String("check")},
    {Icon::CheckCircle, QLatin1String("check-circle")},
    {Icon::Settings, QLatin1String("sliders-horizontal")},
    {Icon::Warning, QLatin1String("warning")},
    {Icon::Error, QLatin1String("warning-octagon")},
    {Icon::Loader, QLatin1String("circle-notch")},
    {Icon::Copy, QLatin1String("copy")},
    {Icon::Export, QLatin1String("download-simple")},
};
}

QList<IconDefinition> iconCatalog() {
    ::qInitResources_resources();
    QList<IconDefinition> catalog;
    catalog.reserve(std::size(iconNames));
    for (const auto& [icon, name] : iconNames)
        catalog.append({icon, name, QStringLiteral("desktop/resources/icons/%1.svg").arg(name)});
    return catalog;
}

QString iconResourcePath(Icon icon) {
    const auto* found = std::ranges::find(iconNames, icon, &IconName::icon);
    if (found == std::end(iconNames))
        return {};
    return QStringLiteral(":/icons/%1.svg").arg(found->name);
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
    const auto* found = std::ranges::find(driverIcons, driver, &DriverIcon::driver);
    return found == std::end(driverIcons) ? Icon::Database : found->icon;
}
}
