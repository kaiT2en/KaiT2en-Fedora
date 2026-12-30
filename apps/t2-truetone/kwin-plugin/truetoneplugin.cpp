// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Julian A. <jul.alx@outlook.com>

#include "truetoneplugin.h"

#include <kwin/core/backendoutput.h>
#include <kwin/core/outputbackend.h>
#include <kwin/core/session.h>
#include <kwin/main.h>

#include <QDBusConnection>
#include <QDBusMessage>

#include <algorithm>
#include <cmath>

namespace
{
constexpr QLatin1StringView DBUS_SERVICE("org.kait2en.KWin.TrueTone");
constexpr QLatin1StringView DBUS_PATH("/TrueTone");
constexpr double MIN_GAIN = 0.05;
constexpr double MAX_GAIN = 1.0;

float sanitizeGain(double value)
{
    if (!std::isfinite(value)) {
        return 1.0f;
    }
    return static_cast<float>(std::clamp(value, MIN_GAIN, MAX_GAIN));
}
} // namespace

TrueTonePlugin::TrueTonePlugin()
{
    m_watcher.setConnection(QDBusConnection::sessionBus());
    m_watcher.setWatchMode(QDBusServiceWatcher::WatchForUnregistration);
    connect(&m_watcher, &QDBusServiceWatcher::serviceUnregistered, this, &TrueTonePlugin::onClientUnregistered);

    if (auto *backend = KWin::kwinApp()->outputBackend()) {
        for (KWin::BackendOutput *output : backend->outputs()) {
            trackOutput(output);
        }
        connect(backend, &KWin::OutputBackend::outputAdded, this, &TrueTonePlugin::trackOutput);
    }

    if (auto *session = KWin::kwinApp()->session()) {
        connect(session, &KWin::Session::awoke, this, [this]() {
            if (m_active) {
                applyToInternalOutputs(m_factors);
            }
        });
        connect(session, &KWin::Session::activeChanged, this, [this](bool active) {
            if (active && m_active) {
                applyToInternalOutputs(m_factors);
            }
        });
    }

    auto bus = QDBusConnection::sessionBus();
    bus.registerObject(DBUS_PATH, this, QDBusConnection::ExportScriptableSlots);
    bus.registerService(DBUS_SERVICE);
}

TrueTonePlugin::~TrueTonePlugin()
{
    if (m_active && KWin::kwinApp() && !KWin::kwinApp()->isTerminating()) {
        applyToInternalOutputs(QVector3D(1.0f, 1.0f, 1.0f));
    }
    auto bus = QDBusConnection::sessionBus();
    bus.unregisterObject(DBUS_PATH);
    bus.unregisterService(DBUS_SERVICE);
}

void TrueTonePlugin::trackOutput(KWin::BackendOutput *output)
{
    if (!output || !output->isInternal()) {
        return;
    }
    connect(output, &KWin::BackendOutput::enabledChanged, this, [this, output]() {
        if (m_active && output->isEnabled()) {
            output->setChannelFactors(m_factors);
        }
    });
    connect(output, &KWin::BackendOutput::dpmsModeChanged, this, [this, output]() {
        if (m_active && output->isEnabled() && output->dpmsMode() == KWin::BackendOutput::DpmsMode::On) {
            output->setChannelFactors(m_factors);
        }
    });
    if (m_active && output->isEnabled()) {
        output->setChannelFactors(m_factors);
    }
}

void TrueTonePlugin::applyToInternalOutputs(const QVector3D &factors) const
{
    auto *backend = KWin::kwinApp()->outputBackend();
    if (!backend) {
        return;
    }
    for (KWin::BackendOutput *output : backend->outputs()) {
        if (output && output->isInternal() && output->isEnabled()) {
            output->setChannelFactors(factors);
        }
    }
}

void TrueTonePlugin::SetChannelFactors(double red, double green, double blue)
{
    m_factors = QVector3D(sanitizeGain(red), sanitizeGain(green), sanitizeGain(blue));
    m_active = true;

    if (calledFromDBus()) {
        const QString caller = message().service();
        if (!caller.isEmpty() && caller != m_ownerService) {
            if (!m_ownerService.isEmpty()) {
                m_watcher.removeWatchedService(m_ownerService);
            }
            m_ownerService = caller;
            m_watcher.addWatchedService(m_ownerService);
        }
    }

    applyToInternalOutputs(m_factors);
}

void TrueTonePlugin::Reset()
{
    if (!m_ownerService.isEmpty()) {
        m_watcher.removeWatchedService(m_ownerService);
        m_ownerService.clear();
    }
    m_active = false;
    m_factors = QVector3D(1.0f, 1.0f, 1.0f);
    applyToInternalOutputs(m_factors);
}

bool TrueTonePlugin::HasInternalOutput() const
{
    auto *backend = KWin::kwinApp()->outputBackend();
    if (!backend) {
        return false;
    }
    for (KWin::BackendOutput *output : backend->outputs()) {
        if (output && output->isInternal() && output->isEnabled()) {
            return true;
        }
    }
    return false;
}

QString TrueTonePlugin::InternalOutputName() const
{
    auto *backend = KWin::kwinApp()->outputBackend();
    if (!backend) {
        return {};
    }
    for (KWin::BackendOutput *output : backend->outputs()) {
        if (output && output->isInternal() && output->isEnabled()) {
            return output->name();
        }
    }
    return {};
}

QString TrueTonePlugin::Version() const
{
    return QString::fromLatin1(KWIN_PLUGIN_VERSION_STRING);
}

void TrueTonePlugin::onClientUnregistered(const QString &serviceName)
{
    if (serviceName == m_ownerService) {
        Reset();
    }
}

std::unique_ptr<KWin::Plugin> TrueTonePluginFactory::create() const
{
    return std::make_unique<TrueTonePlugin>();
}
