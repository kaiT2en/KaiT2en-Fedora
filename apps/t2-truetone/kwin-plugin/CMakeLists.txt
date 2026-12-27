# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Julian A. <jul.alx@outlook.com>

cmake_minimum_required(VERSION 3.20)
project(t2truetone_kwin VERSION 0.1.0 LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 23)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_AUTOMOC ON)

set(QT_MAJOR_VERSION 6)
find_package(ECM REQUIRED NO_MODULE)
set(CMAKE_MODULE_PATH ${ECM_MODULE_PATH})

include(KDEInstallDirs6)

find_package(Qt6 REQUIRED COMPONENTS Core DBus Gui Widgets)
find_package(KWin REQUIRED)

add_library(t2truetone_kwin MODULE
    truetoneplugin.h
    truetoneplugin.cpp
)

set_target_properties(t2truetone_kwin PROPERTIES
    PREFIX ""
)

target_link_libraries(t2truetone_kwin PRIVATE
    KWin::kwin
    Qt6::Core
    Qt6::DBus
    Qt6::Gui
)

install(TARGETS t2truetone_kwin
    DESTINATION "${KDE_INSTALL_PLUGINDIR}/kwin/plugins"
)
