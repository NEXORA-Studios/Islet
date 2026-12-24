#include "isletbridgeitem.h"

#include <QFileInfo>
#include <QImage>
#include <QPainter>
#include <QQuickWindow>
#include <QtEndian>

namespace {
constexpr quint32 kMagic = 0x49534C54; // "ISLT"
constexpr quint32 kVersion = 1;
constexpr int kHeaderBytes = 64;
}

IsletBridgeItem::IsletBridgeItem(QQuickItem *parent)
    : QQuickPaintedItem(parent)
{
    setFlag(QQuickItem::ItemHasContents, true);
    setRenderTarget(QQuickPaintedItem::FramebufferObject);
    m_timer.setInterval(33);
    connect(&m_timer, &QTimer::timeout, this, &IsletBridgeItem::tick);
    m_timer.start();
    if (m_source.isEmpty()) {
        const QByteArray runtime = qgetenv("XDG_RUNTIME_DIR");
        if (!runtime.isEmpty()) {
            m_source = QString::fromLocal8Bit(runtime) + QStringLiteral("/islet/frame.rgba");
        } else {
            m_source = QStringLiteral("/tmp/islet-frame.rgba");
        }
    }
}

void IsletBridgeItem::setSource(const QString &source)
{
    if (m_source == source) {
        return;
    }
    m_source = source;
    unmap();
    emit sourceChanged();
}

void IsletBridgeItem::unmap()
{
    if (m_file.isOpen()) {
        m_file.unmap(m_data);
        m_file.close();
    }
    m_data = nullptr;
    m_size = 0;
    m_width = m_height = m_stride = m_format = 0;
    m_lastSequence = 0;
}

void IsletBridgeItem::ensureMapped()
{
    if (m_data) {
        return;
    }
    m_file.setFileName(m_source);
    if (!m_file.open(QIODevice::ReadOnly)) {
        return;
    }
    m_size = m_file.size();
    if (m_size < kHeaderBytes) {
        m_file.close();
        m_size = 0;
        return;
    }
    m_data = m_file.map(0, m_size);
    if (!m_data) {
        m_file.close();
        m_size = 0;
    }
}

quint64 IsletBridgeItem::headerSequence() const
{
    if (!m_data || m_size < kHeaderBytes) {
        return 0;
    }
    return qFromLittleEndian<quint64>(m_data + 24);
}

void IsletBridgeItem::tick()
{
    if (m_data && QFileInfo(m_source).size() != m_size) {
        unmap();
    }
    ensureMapped();
    if (!m_data) {
        return;
    }
    const quint32 magic = qFromLittleEndian<quint32>(m_data);
    const quint32 version = qFromLittleEndian<quint32>(m_data + 4);
    const quint32 width = qFromLittleEndian<quint32>(m_data + 8);
    const quint32 height = qFromLittleEndian<quint32>(m_data + 12);
    const quint32 stride = qFromLittleEndian<quint32>(m_data + 16);
    const quint32 format = qFromLittleEndian<quint32>(m_data + 20);
    const quint64 sequence = qFromLittleEndian<quint64>(m_data + 24);
    if (magic != kMagic || version != kVersion || width == 0 || height == 0) {
        return;
    }
    if (stride < width * 4 || qint64(kHeaderBytes) + qint64(stride) * height > m_size) {
        return;
    }
    m_width = width;
    m_height = height;
    m_stride = stride;
    m_format = format;
    if (sequence != m_lastSequence) {
        m_lastSequence = sequence;
        update();
    }
}

void IsletBridgeItem::paint(QPainter *painter)
{
    if (!m_data || m_width == 0 || m_height == 0 || m_format != 0) {
        painter->fillRect(boundingRect(), Qt::black);
        return;
    }
    // Copy before handing to QImage: the mapped file may be updated by the writer while
    // we paint, and QImage does not own the buffer.
    QImage view(m_data + kHeaderBytes, int(m_width), int(m_height), int(m_stride), QImage::Format_RGBA8888);
    const QImage frame = view.copy();
    painter->setRenderHint(QPainter::SmoothPixmapTransform, true);
    painter->drawImage(boundingRect(), frame);
}
